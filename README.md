# Trainer

A workout coach for [VioletOS](https://github.com/Immortal-Protocols/VioletOS) phones. Companion Violet plans today's workout from who you are and what you did before. Then Trainer coaches you through it out loud, over your music.

- **Planned by Violet, with no server.** Trainer asks the paired Mac's model through `/dev/violet/agent` (`violet::agent::Ask`, with a strict JSON Schema). The phone checks and clamps the answer, and works out progressions from your history itself (double progression). When the Mac can't be reached, Trainer plans from its own library of about 100 exercises.
- **A coach in your ear.** Every line a workout can need is known before it starts. Violet's voice renders them on the Mac while you look at the plan (`violet::agent::Speak`), and the phone keeps them. Cues are instant and on time, with no network during the workout. Without the voice, the coach uses tones.
- **Music at full quality.** Violet only ever uses the phone's own microphone, so Bluetooth headphones stay on A2DP. While the coach speaks, it ducks other apps' audio (`violet::device::duck`).
- **Hands busy.** A big Done key, reps and load steppers, rings for timed work and rests, and an effort check after each exercise. Headphone play/pause finishes a set. Violet can drive Trainer by voice through `app_api`: `status`, `done`, `skip`, `pause`, `resume`, `rest`, `plan` and `end`.

## Requirements

Trainer builds against the VioletOS SDK that includes speech for apps and ducking ([VioletOS#600](https://github.com/Immortal-Protocols/VioletOS/pull/600)). On older systems it still runs: it skips ducking, and without speech it uses tones. Its capabilities are `audio-out` and `llm` (`manifest.txt`).

## Build and test

Like any Store app, Trainer builds inside a VioletOS checkout's app workspace, where `violet.workspace = true` resolves to that checkout's SDK. From the VioletOS checkout:

```sh
python3 tools/store_build.py build ../violet-trainer --out ../violet-trainer-release
```

For the host unit tests and screen previews, make a workspace whose `violet` dependency points at the checkout's `apps/lib/violet` (as `tools/agent-workspace/Cargo.toml` does), with this repository as a member, then run:

```sh
cargo test -p trainer
SHOTS=/tmp/trainer-shots cargo test -p trainer scene   # every screen as a PPM
```

## Code

| File | What it does |
| --- | --- |
| `src/model.rs` | The data: profile, today's ask, plan, session log |
| `src/planner.rs` | Violet's prompt and schema, checking the answer, the offline planner |
| `src/library.rs`, `src/progression.rs`, `src/history.rs` | Exercises, load suggestions, past sessions |
| `src/session.rs` | The live workout as a pure, clock-driven state machine |
| `src/coach.rs` | What the coach says, for every event |
| `src/voice.rs`, `src/audio.rs` | The voice cache and the audio engine that ducks music |
| `src/store.rs` | Profile, plan, workout in progress and history under `/data/trainer` |
| `src/ui/` | The screens and the event loop |
