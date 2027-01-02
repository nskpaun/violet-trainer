# Trainer

A live workout coach for [VioletOS](https://github.com/Immortal-Protocols/VioletOS) phones. You talk, the coach answers, you can cut it off, and it uses tools while you talk: it learns your fitness background, plans today's workout with you, coaches it set by set with timers, logs what you did with calories, and celebrates the end.

- **A live call, not prepared lines.** Tap **Start Workout** (or **Speak** until your Fitness Profile is done) and you are in a call with your coach. The phone's Agent keeps the microphone and speaker; the model on your paired Mac is the coach, with Trainer's own prompts and tools (`violet::agent::Session`, an app live session). Barge-in, turn taking and speech come from Violet's own conversation engine.
- **The original's coach.** Five personas with the original prompts: the Fitness Profile intake, the planner that builds the workout with you and hands off silently, the live coach, the passive logger ("Just log") and typed chat. The plan is the original's loop-task grid, and every tool has its original name, description and result text.
- **Plan, timers and log on screen.** The call screen shows the countdown or the workout's name, the timer's keys (X, Pause, Start, Reset), every set logged with its calories, touch Done and Skip, and the plan overview. The edge of the glass glows while you or the coach speak. A timer counts at the top edge while Trainer is behind.
- **Typed chat too.** The same coach in writing ("Message Trainer..."), the four quick actions, workout cards, and the record of every call.
- **Never stuck.** A failed start is retried once, then says why and offers the scripted coach, which walks today's plan by touch. A dropped call is said once; timers and the log carry on and the call rejoins by itself.
- **Your data stays on the phone.** Plans, history, the Fitness Profile, the chat and the memory note are kept in five small files under `/data/trainer`. On Codex or Claude what you say, your plan, profile and memory go to that model's maker; on Inkling nothing leaves the Mac.

## Requirements

- VioletOS with app live sessions: API level 2 (`min-api: 2` in `manifest.txt`; the runtime refuses to install Trainer on an older system).
- The Violet companion on your Mac, with the phone's Agent in Mac mode. The companion hosts the coach.
- Capabilities (`manifest.txt`): `audio-out` (the chime, tones and the scripted coach), `llm` and `mic` (a live session needs both; typed chat needs `llm`).

## Build and test

Like any Store app, Trainer builds inside a VioletOS checkout's app workspace, where `violet.workspace = true` resolves to that checkout's SDK. From the VioletOS checkout:

```sh
python3 tools/store_build.py build ../violet-trainer --out ../violet-trainer-release
```

For the host tests and the screen previews, make a workspace whose `violet` dependency points at the checkout's `apps/lib/violet` (as `tools/agent-workspace/Cargo.toml` does), with this repository as a member, then run:

```sh
cargo test -p trainer
SHOTS=/tmp/trainer-shots cargo test -p trainer scene   # every screen and state as a PPM
```

The tests drive the screens against a fake call link and a fake model, so they need neither a phone nor a Mac. `TRAINER_SCENE=<name>` starts the app on one preview (the names are in `src/ui/scenes.rs`).

## Code

| File | What it does |
| --- | --- |
| `src/ui/mod.rs` | The app and its event loop: the call pumped at 10 Hz, typed chat and the model's jobs off the UI thread, the chime and cues, the audio stream held for the whole call, the top edge |
| `src/ui/screens.rs` | Every screen laid out from the app's state: Today, Call, Plan, Overview, Fitness Profile, Chat, Exercise History, Celebration, Share, Settings, Choose Voice, Memory, and the sheets |
| `src/ui/words.rs` | The words and figures the screens show: durations, intensity, exercise types, the share texts, day titles, the thinking verbs, the voices |
| `src/ui/compose.rs` | Typed chat's field on the system keyboard |
| `src/ui/layout.rs`, `src/ui/draw.rs` | What stands where (one list for drawing and touch), and drawing it in Violet's look |
| `src/ui/scenes.rs` | Previews of every screen and state, drawn by the tests |
| `src/engine/mod.rs` | The original's loop-task engine: tasks, sets by steps, cells to do, done or skipped; selectors, the seven commands, the three listings and the markdown form |
| `src/engine/intake.rs` | The voice intake on the same engine: the six Fitness Profile sections, prefill, `trainer_intake_command`, the Training Assessment summary |
| `src/engine/names.rs` | Seconds, reps and rests read from names (`Plank [45s]`, `Rest 45s`, `x12`) |
| `src/tools.rs` | Every tool the coach can call, with the original names, descriptions, schemas and result strings; which persona gets which |
| `src/personas.rs` | The five prompts (live coach, planner, passive logger, text planner, intake), the start rule, the start context and kickoffs |
| `src/live.rs` | The live call over `violet::agent::Session`: tools answered, touches, timers, mute, drops and rejoins, End |
| `src/chat.rs` | Typed chat as a tool loop over `violet::agent::Ask`, quick actions, the first message, the morning check-in, after-call jobs |
| `src/timer.rs` | One countdown on a wall-clock end time; start, check, dismiss, and touch-only pause, resume and reset |
| `src/entries.rs` | Logged items, calories and the rest estimated on the phone from MET values, `recent_exercise_entries`, personal records |
| `src/memory.rs` | The memory note: dated appends, compression past 12,000 characters, capped at 15,000 |
| `src/data.rs` | Everything kept, in memory: profile, intake, plans (never deleted), entries, the chat; which plan is today's |
| `src/storage.rs` | The five files under `/data/trainer`, inside the emulator's 512 KiB and 8 files; caps, pruning, a full disk that is never silent |
| `src/migrate.rs` | A first-version install moved over once: profile to intake facts, history to entries, the plan to a grid |
| `src/fallback.rs` | The scripted coach, by touch, when no live call is possible or while a dropped call rejoins |
| `src/clock.rs` | The local day, the temporal block and the HARD RULE footer, in the zone Settings names |
| `src/audio.rs` | The audio engine: chime, tones and the scripted coach's lines over music |
| `src/model.rs`, `src/planner.rs`, `src/library.rs`, `src/history.rs`, `src/session.rs`, `src/progression.rs`, `src/coach.rs` | The first version's model: read by the migration, and the offline planner, library and cue lines the scripted coach uses |
