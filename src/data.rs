//! Everything Trainer keeps, in memory, and how each part reaches the disk
//! (storage.rs has the files). The profile, settings, intake and memory note
//! are one small state file; plans are kept forever (today's in a file of
//! their own, older ones in an archive); entries and the chat are lines.
use crate::clock::Clock;
use crate::engine::Board;
use crate::entries::Entry;
use crate::memory::Memory;
use crate::personas::Persona;
use crate::storage::{self, Store};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Units {
    #[default]
    Lb,
    Kg,
}

impl Units {
    pub fn word(self) -> &'static str {
        match self {
            Units::Lb => "lb",
            Units::Kg => "kg",
        }
    }
}

/// Where a live call is shown (Settings, "Call screen"): on Violet's Agent
/// screen (purple, the default) or on Trainer's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CallScreen {
    #[default]
    Violet,
    Trainer,
}

impl CallScreen {
    pub fn surface(self) -> violet::agent::Surface {
        match self {
            CallScreen::Violet => violet::agent::Surface::Agent,
            CallScreen::Trainer => violet::agent::Surface::App,
        }
    }
}

/// Who the workouts are for (Settings), what `basic_medical_info` reads and
/// what prefills the intake's Basic Information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Profile {
    /// First name, for the chat's first message.
    pub name: String,
    pub age: Option<u32>,
    pub sex: Option<String>,
    pub height_in: Option<f32>,
    pub weight_lb: Option<f32>,
    pub units: Units,
}

impl Profile {
    pub fn weight_kg(&self) -> f32 {
        self.weight_lb.map_or(75.0, |w| w * 0.4536)
    }
    pub fn demographics(&self) -> crate::engine::intake::Demographics {
        crate::engine::intake::Demographics { age: self.age, sex: self.sex.clone(), height_in: self.height_in, weight_lb: self.weight_lb }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Coach,
    /// An action card (logged entry, workout, celebration, welcome); never sent to a model.
    Card,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Celebration {
    pub workout_name: String,
    pub motivational_message: String,
    pub shareable_message: String,
    pub duration_min: u32,
    pub calories: u32,
    pub exercises: u32,
    pub records: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum Card {
    Entry { id: u64 },
    Workout { plan: String },
    Celebration(Celebration),
    Welcome,
    Timer { label: String, secs: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    #[serde(default = "storage::schema")]
    pub v: u32,
    pub id: u64,
    pub at: i64,
    pub role: Role,
    #[serde(default)]
    pub text: String,
    /// Said in a call (as heard), not typed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub call: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<Card>,
    /// A summary standing for older messages (typed chat past 150).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub summary: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    #[serde(default = "storage::schema")]
    pub v: u32,
    pub id: String,
    pub name: String,
    pub created: i64,
    pub updated: i64,
    pub board: Board,
}

/// A workout in progress: it stays today's plan past midnight and its
/// persona wins after a dropped call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Live {
    pub persona: Persona,
    #[serde(default)]
    pub plan: Option<String>,
    pub started: i64,
    /// Where this call is shown; a rejoin keeps it.
    #[serde(default)]
    pub screen: CallScreen,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub v: u32,
    pub next_id: u64,
    pub profile: Profile,
    pub intake: Board,
    /// "Not now" on the intake.
    pub intake_put_off: bool,
    pub memory: Memory,
    /// One of the four voices; None: the default.
    pub voice: Option<String>,
    /// Where live calls are shown.
    pub call_screen: CallScreen,
    /// The welcome card was dismissed.
    pub welcome_seen: bool,
    /// The chat's first message was put in.
    pub chat_opened: bool,
    /// Local day of the last morning check-in.
    pub checkin_day: Option<i64>,
    pub unread: u32,
    pub live: Option<Live>,
    /// The first version's files were read in.
    pub migrated: bool,
    /// Typed chat's summary of the oldest messages.
    pub summary: Option<crate::chat::Summary>,
}

impl Default for State {
    fn default() -> Self {
        State {
            v: storage::SCHEMA,
            next_id: 1,
            profile: Profile::default(),
            intake: crate::engine::intake::new_assessment(&Default::default()),
            intake_put_off: false,
            memory: Memory::default(),
            voice: None,
            call_screen: CallScreen::Violet,
            welcome_seen: false,
            chat_opened: false,
            checkin_day: None,
            unread: 0,
            live: None,
            migrated: false,
            summary: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct PlanFile {
    v: u32,
    plans: Vec<Plan>,
}

pub struct Data {
    pub store: Store,
    pub state: State,
    /// Oldest first.
    pub plans: Vec<Plan>,
    /// Oldest first.
    pub entries: Vec<Entry>,
    /// Oldest first.
    pub chat: Vec<Message>,
    /// Things the app must tell the person (a save that failed, pruning).
    pub notices: Vec<String>,
    /// The plans as the archive file holds them (to see when one changed).
    archived: Vec<Plan>,
}

impl Data {
    /// Open the folder, moving a first-version install over first.
    pub fn open(store: Store, clock: &Clock) -> Data {
        crate::migrate::run(&store, clock);
        let state: State = store.read_json(storage::STATE).unwrap_or_else(|| {
            let mut s = State::default();
            s.intake = crate::engine::intake::new_assessment(&s.profile.demographics());
            s
        });
        let today: Option<PlanFile> = store.read_json(storage::TODAY);
        let archive: Option<PlanFile> = store.read_json(storage::PLANS);
        let archived: Vec<Plan> = archive.as_ref().map(|a| a.plans.clone()).unwrap_or_default();
        let mut plans: Vec<Plan> = archive.map(|a| a.plans).unwrap_or_default();
        for p in today.map(|t| t.plans).unwrap_or_default() {
            if !plans.iter().any(|q| q.id == p.id) {
                plans.push(p);
            }
        }
        plans.sort_by_key(|p| p.created);
        let mut entries: Vec<Entry> = store.read_lines(storage::ENTRIES);
        entries.sort_by_key(|e| e.at);
        let mut chat: Vec<Message> = store.read_lines(storage::CHAT);
        chat.sort_by_key(|m| (m.at, m.id));
        let mut d = Data { store, state, plans, entries, chat, notices: Vec::new(), archived };
        let plan_ids = d.plans.iter().filter_map(|p| p.id.strip_prefix('w').and_then(|n| n.parse::<u64>().ok()));
        let top = d.entries.iter().map(|e| e.id).chain(d.chat.iter().map(|m| m.id)).chain(plan_ids).max().unwrap_or(0);
        d.state.next_id = d.state.next_id.max(top + 1);
        if !d.store.exists(storage::STATE) {
            d.save_state();
        }
        d.save_plans(clock);
        d
    }

    pub fn id(&mut self) -> u64 {
        let id = self.state.next_id;
        self.state.next_id += 1;
        id
    }

    /// Run a write; if it fails, prune, retry once, and say what happened.
    fn persist(&mut self, what: &str, op: impl Fn(&Store) -> io::Result<()>) -> bool {
        match op(&self.store) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("trainer: could not save {what}: {e}");
                // Only a full disk or quota is worth losing the oldest lines for; any other
                // error is tried once more as it is.
                let full = storage::is_full(&e);
                if full {
                    self.prune_hard();
                }
                match op(&self.store) {
                    Ok(()) if full => {
                        self.notices.push(format!("Storage was full, so the oldest chat and history were removed to save {what}."));
                        true
                    }
                    Ok(()) => true,
                    Err(e) if storage::is_full(&e) => {
                        self.notices.push(format!("Storage is full: {what} could not be saved."));
                        false
                    }
                    Err(e) => {
                        self.notices.push(format!("Trainer could not save {what} ({e})."));
                        false
                    }
                }
            }
        }
    }

    pub fn save_state(&mut self) -> bool {
        let state = self.state.clone();
        self.persist("your settings", |s| s.write_json(storage::STATE, &state))
    }

    /// Today's and yesterday's plans and the one in progress go to the small
    /// file; older ones go to the archive, which is written only when its
    /// plans (or an edit to one of them) change.
    pub fn save_plans(&mut self, clock: &Clock) -> bool {
        let today = clock.today();
        let live = self.state.live.as_ref().and_then(|l| l.plan.clone());
        let (recent, old): (Vec<&Plan>, Vec<&Plan>) =
            self.plans.iter().partition(|p| clock.day_of(p.created) >= today - 1 || live.as_deref() == Some(p.id.as_str()));
        let recent = PlanFile { v: storage::SCHEMA, plans: recent.into_iter().cloned().collect() };
        let mut ok = true;
        if old.len() != self.archived.len() || old.iter().zip(&self.archived).any(|(a, b)| *a != b) {
            let mut old: Vec<Plan> = old.into_iter().cloned().collect();
            // The archive keeps the newest plans that fit its cap.
            loop {
                let bytes = serde_json::to_vec(&PlanFile { v: storage::SCHEMA, plans: old.clone() }).unwrap_or_default();
                if (bytes.len() as u64) <= storage::CAP_PLANS || old.is_empty() {
                    break;
                }
                let n = (old.len() / 8).max(1);
                let gone: Vec<String> = old.drain(..n).map(|p| p.id).collect();
                self.plans.retain(|p| !gone.contains(&p.id));
            }
            let file = PlanFile { v: storage::SCHEMA, plans: old };
            ok &= self.persist("older workouts", |s| s.write_json(storage::PLANS, &file));
            self.archived = file.plans;
        }
        ok & self.persist("today's workout", |s| s.write_json(storage::TODAY, &recent))
    }

    /// A new plan; always new, never a replacement.
    pub fn add_plan(&mut self, name: &str, board: Board, clock: &Clock) -> String {
        let id = format!("w{}", self.id());
        self.plans.push(Plan { v: storage::SCHEMA, id: id.clone(), name: name.into(), created: clock.utc_ms, updated: clock.utc_ms, board });
        self.save_state();
        self.save_plans(clock);
        id
    }

    pub fn plan(&self, id: &str) -> Option<&Plan> {
        self.plans.iter().find(|p| p.id == id)
    }

    pub fn plan_mut(&mut self, id: &str) -> Option<&mut Plan> {
        self.plans.iter_mut().find(|p| p.id == id)
    }

    /// The newest plan of any day (what `workout_command` acts on).
    pub fn newest_plan(&self) -> Option<&Plan> {
        self.plans.iter().max_by_key(|p| (p.created, p.updated))
    }

    /// Today's plan: the newest created on the local day, or the one in
    /// progress when the workout crossed midnight.
    pub fn today_plan(&self, clock: &Clock) -> Option<&Plan> {
        let today = clock.today();
        self.plans
            .iter()
            .filter(|p| clock.day_of(p.created) == today)
            .max_by_key(|p| (p.created, p.updated))
            .or_else(|| self.state.live.as_ref().and_then(|l| l.plan.as_deref()).and_then(|id| self.plan(id)))
    }

    pub fn add_entry(&mut self, mut e: Entry) -> u64 {
        if e.id == 0 {
            e.id = self.id();
        }
        let id = e.id;
        self.entries.push(e.clone());
        if self.persist("the logged exercise", |s| s.append_line(storage::ENTRIES, &e)) && self.store.size(storage::ENTRIES) > storage::CAP_ENTRIES {
            self.prune_entries(4);
        }
        id
    }

    pub fn delete_entry(&mut self, id: u64) -> Option<Entry> {
        let i = self.entries.iter().position(|e| e.id == id)?;
        let e = self.entries.remove(i);
        let all = self.entries.clone();
        self.persist("the exercise history", |s| s.write_lines(storage::ENTRIES, &all));
        Some(e)
    }

    pub fn add_message(&mut self, role: Role, text: &str, call: bool, card: Option<Card>, at: i64) -> u64 {
        let id = self.id();
        let m = Message { v: storage::SCHEMA, id, at, role, text: text.into(), call, card, summary: false };
        self.chat.push(m.clone());
        if self.persist("the chat", |s| s.append_line(storage::CHAT, &m)) && self.store.size(storage::CHAT) > storage::CAP_CHAT {
            self.prune_chat(4);
        }
        id
    }

    /// Rewrite the chat file from memory (after a summary replaced messages).
    pub fn save_chat(&mut self) -> bool {
        let all = self.chat.clone();
        self.persist("the chat", |s| s.write_lines(storage::CHAT, &all))
    }

    /// Clear History: the chat and call transcripts only.
    pub fn clear_chat(&mut self) {
        self.chat.clear();
        self.state.chat_opened = false;
        self.state.unread = 0;
        self.state.summary = None;
        self.store.remove(storage::CHAT);
        self.save_state();
    }

    /// Clear all data.
    pub fn clear_all(&mut self, clock: &Clock) {
        for f in [storage::STATE, storage::TODAY, storage::PLANS, storage::ENTRIES, storage::CHAT] {
            self.store.remove(f);
        }
        let migrated = self.state.migrated;
        self.state = State { migrated, ..State::default() };
        self.plans.clear();
        self.entries.clear();
        self.chat.clear();
        self.archived.clear();
        self.save_state();
        self.save_plans(clock);
    }

    /// Drop the oldest 1/`part` of the chat, keeping the last day's
    /// messages unless they alone are past the cap.
    fn prune_chat(&mut self, part: usize) {
        let newest = self.chat.last().map_or(0, |m| m.at);
        let older = self.chat.iter().take_while(|m| newest - m.at >= 86_400_000).count();
        let share = (self.chat.len() / part).max(1);
        let n = if older > 0 { share.min(older) } else { share.min(self.chat.len()) };
        self.chat.drain(..n);
        let all = self.chat.clone();
        let _ = self.store.write_lines(storage::CHAT, &all);
    }

    fn prune_entries(&mut self, part: usize) {
        let n = (self.entries.len() / part).max(1).min(self.entries.len());
        self.entries.drain(..n);
        let all = self.entries.clone();
        let _ = self.store.write_lines(storage::ENTRIES, &all);
    }

    /// The disk is full: make room everywhere, oldest first.
    fn prune_hard(&mut self) {
        self.prune_chat(3);
        self.prune_entries(4);
        let n = self.archived.len() / 4;
        if n > 0 {
            let gone: Vec<String> = self.archived.drain(..n).map(|p| p.id).collect();
            self.plans.retain(|p| !gone.contains(&p.id));
            let old: Vec<Plan> = self.plans.iter().filter(|p| self.archived.iter().any(|a| a.id == p.id)).cloned().collect();
            let _ = self.store.write_json(storage::PLANS, &PlanFile { v: storage::SCHEMA, plans: old.clone() });
            self.archived = old;
        }
        for stray in self.store.others(&[storage::STATE, storage::TODAY, storage::PLANS, storage::ENTRIES, storage::CHAT]) {
            self.store.remove(&stray);
        }
    }

    /// Settings changed the profile: Basic Information gets what is new.
    pub fn set_profile(&mut self, p: Profile) {
        let facts = crate::engine::intake::demographic_facts(&p.demographics());
        self.state.profile = p;
        crate::engine::intake::prefill(&mut self.state.intake, 1, &facts);
        self.save_state();
    }

    pub fn state_summary(&self) -> Option<crate::chat::Summary> {
        self.state.summary.clone()
    }

    pub fn set_summary(&mut self, s: Option<crate::chat::Summary>) {
        self.state.summary = s;
        self.save_state();
    }

    /// The last `n` transcript messages (user and coach, no cards or summaries).
    pub fn last_messages(&self, n: usize) -> Vec<&Message> {
        let talk: Vec<&Message> = self.chat.iter().filter(|m| m.role != Role::Card && !m.summary && !m.text.trim().is_empty()).collect();
        talk[talk.len().saturating_sub(n)..].to_vec()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::clock::tests::clock;
    use crate::engine::Board;

    pub fn open(tag: &str) -> Data {
        Data::open(Store::open(storage::temp_dir(tag)), &clock())
    }

    fn workout(d: &mut Data, c: &Clock, n: usize) {
        let mut b = Board::default();
        for cmd in [
            r#"add "Warm up: Bike 5 min [300s]""#,
            r#"add "Goblet Squat 3x10" --loop 3"#,
            r#"add "Push/Pull Superset" --steps "Push-ups x12" "DB Row x10/side" "Rest 60s" --loop 3"#,
            r#"add "Plank [45s]" --loop 2"#,
            r#"add "Romanian Deadlift 3x8" --loop 3"#,
            r#"add "Cooldown stretch""#,
        ] {
            b.run(cmd).unwrap();
        }
        b.run("done 1").unwrap();
        b.run("done 2").unwrap();
        b.run("done 3").unwrap();
        let id = d.add_plan(&format!("Full Body Strength {n}"), b, c);
        for i in 0..16 {
            d.add_entry(Entry {
                at: c.utc_ms + i * 60_000,
                plan: Some(id.clone()),
                sel: Some(format!("2.i{}", i % 3 + 1)),
                text: format!("Goblet squat set {}, 10 reps at 40 lb, moderate effort, about 8 calories", i % 3 + 1),
                label: "10 Goblet Squat".into(),
                name: "Goblet Squat".into(),
                kcal: Some(8.0),
                min: Some(1.0),
                intensity: Some(6),
                reps: Some(10),
                load: Some(40.0),
                ..Entry::default()
            });
        }
        for i in 0..30 {
            let role = if i % 2 == 0 { Role::User } else { Role::Coach };
            d.add_message(role, "Done, twelve reps at forty. Nice work, rest sixty seconds and get ready for set two.", true, None, c.utc_ms + i * 30_000);
        }
    }

    #[test]
    fn sixty_workouts_fit_the_emulator_quota() {
        let mut d = open("sixty");
        d.store.sync = false;
        for i in 0..40 {
            d.state.memory.write("Prefers morning sessions; left knee fine on squats; likes supersets.", "2027-01-01");
            let _ = i;
        }
        d.save_state();
        let start = clock();
        for n in 0..60 {
            let c = start.with_ms(start.utc_ms + n as i64 * 86_400_000);
            workout(&mut d, &c, n);
            d.save_plans(&c);
            let (bytes, files) = d.store.usage();
            assert!(bytes <= storage::QUOTA, "workout {n}: {bytes} bytes");
            assert!(files < storage::MAX_FILES, "workout {n}: {files} files");
        }
        assert!(d.notices.is_empty(), "{:?}", d.notices);
        // All 60 plans are still there, and at least the last month of entries.
        assert_eq!(d.plans.len(), 60);
        assert!(d.entries.len() >= 30 * 16, "{}", d.entries.len());
        // It all reads back.
        let back = Data::open(d.store.clone(), &start.with_ms(start.utc_ms + 60 * 86_400_000));
        assert_eq!(back.plans.len(), 60);
        assert_eq!(back.entries.len(), d.entries.len());
        assert_eq!(back.chat.len(), d.chat.len());
        let _ = std::fs::remove_dir_all(&d.store.dir);
    }

    #[test]
    fn a_failed_write_that_is_not_a_full_disk_is_retried_told_and_prunes_nothing() {
        let mut d = open("full");
        let c = clock();
        d.add_message(Role::User, "hello", false, None, c.utc_ms);
        // A folder where the file should be makes every write fail (not a full disk).
        std::fs::remove_file(d.store.path(storage::ENTRIES)).ok();
        std::fs::create_dir_all(d.store.path(storage::ENTRIES).join("x")).unwrap();
        d.add_entry(Entry { at: c.utc_ms, text: "Squats".into(), ..Entry::default() });
        // The retry still fails and the person is told, without the word "full" and
        // without losing the oldest chat to a prune.
        assert!(d.notices.iter().any(|n| n.contains("could not save") && !n.contains("full")), "{:?}", d.notices);
        assert_eq!(d.chat.len(), 1, "nothing pruned for an error that is not a full disk");
        let _ = std::fs::remove_dir_all(&d.store.dir);
    }

    #[test]
    fn today_is_the_newest_plan_created_today_and_survives_midnight_while_live() {
        let mut d = open("today");
        let c = clock();
        let yesterday = c.with_ms(c.utc_ms - 86_400_000);
        let old = d.add_plan("Yesterday", Board::default(), &yesterday);
        assert!(d.today_plan(&c).is_none());
        assert_eq!(d.newest_plan().unwrap().id, old);
        let a = d.add_plan("A", Board::default(), &c);
        let b = d.add_plan("B", Board::default(), &c.with_ms(c.utc_ms + 1000));
        assert_eq!(d.today_plan(&c).unwrap().id, b);
        assert_ne!(a, b);
        let tomorrow = c.with_ms(c.utc_ms + 86_400_000);
        assert!(d.today_plan(&tomorrow).is_none());
        d.state.live = Some(Live { persona: Persona::Coach, plan: Some(b.clone()), started: c.utc_ms, screen: Default::default() });
        assert_eq!(d.today_plan(&tomorrow).unwrap().id, b);
        let _ = std::fs::remove_dir_all(&d.store.dir);
    }

    #[test]
    fn an_edit_to_an_archived_plan_is_saved() {
        let mut d = open("archived-edit");
        let c = clock();
        let mut b = Board::default();
        b.run(r#"add "Goblet Squat 3x10""#).unwrap();
        let old = d.add_plan("Old", b, &c.with_ms(c.utc_ms - 3 * 86_400_000));
        d.save_plans(&c);
        let p = d.plan_mut(&old).unwrap();
        p.board.run("done 1").unwrap();
        p.updated = c.utc_ms;
        d.save_plans(&c);
        let back = Data::open(d.store.clone(), &c);
        assert!(back.plan(&old).unwrap().board.complete(), "the mark on a 3-day-old plan survives a restart");
        let _ = std::fs::remove_dir_all(&d.store.dir);
    }
}
