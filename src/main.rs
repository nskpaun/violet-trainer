//! Trainer: a live call with a coach. You talk, it answers, you can cut it
//! off, and it uses tools while you talk: it plans today's workout with you,
//! coaches it set by set, logs what you did and celebrates the end.
//!
//! - The call is an app session held by the phone's Agent (`caps: llm mic`,
//!   API level 2, `violet::agent::Session`): the Agent keeps the microphone
//!   and speaker, the Mac's model is the coach, and Trainer runs the tools
//!   (live.rs, tools.rs) with the original's prompts (personas.rs).
//! - The plan engine is the original's loop-task grid (engine/); the same
//!   engine runs the voice intake (engine/intake.rs).
//! - Typed chat is its own path through `violet::agent::Ask` (chat.rs).
//! - Everything is kept in a handful of files under /data/trainer
//!   (storage.rs, data.rs); a first-version install moves over (migrate.rs).
//! - With no live call, a scripted coach walks the plan by touch (fallback.rs).
mod audio;
mod chat;
mod clock;
mod data;
mod entries;
mod fallback;
mod memory;
mod migrate;
mod personas;
mod tools;
mod ui;

// Helpers kept for the tests and for what is still to come (a storage
// gauge, steppers on the call screen, the audio route note).
#[allow(dead_code)]
mod engine;
#[allow(dead_code)]
mod live;
#[allow(dead_code)]
mod storage;
#[allow(dead_code)]
mod timer;

// The first version's model, kept because migrate.rs reads its files and
// fallback.rs plans offline and speaks its cue lines with it.
#[allow(dead_code)]
mod coach;
#[allow(dead_code)]
mod history;
#[allow(dead_code)]
mod library;
#[allow(dead_code)]
mod model;
#[allow(dead_code)]
mod planner;
#[allow(dead_code)]
mod progression;
#[allow(dead_code)]
mod session;

fn main() {
    ui::run();
}
