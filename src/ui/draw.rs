//! Drawing a laid-out screen in the phone's own look (Studio): a white page,
//! grey tiles, one black key, Inter, thin figures, Trainer's green for what is
//! done and red for End. Every part is drawn from the same list the finger is
//! tested against, inside the area asked for.
use super::layout::{Hit, Ink, Kind, Mark, Page, Part, Tone, FADE};
use super::screens::style;
use violet::faceplate::{self as fp, kit, look, ring, studio as st, touch::Pressed, touch::Touch, Typography, SCALE};
use violet::shop::parts::{self as p, Look, Says, There};
use violet::{Canvas, Color};

/// Trainer's accent (the original's green) and End's red.
pub const GREEN: Color = st::GOAL;
pub const RED: Color = 0xFFD7372B;
const RED_DOWN: Color = 0xFFA82A21;
const WHITE: Color = 0xFFFFFFFF;
const GOLD: Color = 0xFFF2B01E;

/// The page within `area`: its ground, what scrolls, the soft edges, what stands
/// fixed, and a sheet with the shade under it.
pub fn page(cv: &mut Canvas, f: &Typography, page: &Page, off: f32, touch: &Touch<Hit>, t: f64, area: violet::Rect) {
    let off = fp::snap(off);
    cv.set_clip(area);
    cv.in_the_dark(look::exchanged());
    st::page(cv);
    let pressed = |part: &Part| part.hit.map_or_else(Pressed::default, |h| touch.of(&h));
    let max = page.max_scroll();
    let window = fp::bounds(0.0, page.window.0, 360.0, page.window.1 - page.window.0);
    cv.set_clip(area.intersect(window));
    cv.shifted(-fp::px(off), |cv| {
        for part in page.parts.iter().filter(|x| x.scrolls) {
            let seen = Part { at: page.seen(part, off), ..part.clone() };
            one(cv, f, &seen, pressed(part), t);
        }
    });
    cv.set_clip(area);
    if max > 0.0 {
        let (head, foot) = st::edges(off, max);
        st::head_edge_at(cv, page.window.0, head);
        if page.footed() {
            st::foot_edge_between(cv, page.window.1 - FADE, page.window.1, foot);
        } else {
            st::foot_edge(cv, page.window.1, foot);
        }
    }
    for part in page.parts.iter().filter(|x| !x.scrolls) {
        one(cv, f, part, pressed(part), t);
    }
    if !page.sheet.is_empty() {
        fp::afar::over(cv, 1.0);
        cv.above(|cv| {
            for part in &page.sheet {
                one(cv, f, part, pressed(part), t);
            }
        });
    }
    cv.reset_clip();
}

fn ink(i: Ink) -> Color {
    match i {
        Ink::Ink => p::INK,
        Ink::Soft => p::SOFT,
        Ink::Faint => p::FAINT,
        Ink::Green => GREEN,
        Ink::Red => RED,
    }
}

fn look_of(t: Tone) -> Look {
    match t {
        Tone::Dark => Look::DARK,
        Tone::Light => Look::LIGHT,
        Tone::Red => Look { rest: RED, down: RED_DOWN, ink: WHITE },
        Tone::Green => Look { rest: GREEN, down: 0xFF2E5E3B, ink: WHITE },
    }
}

/// A box of `c` at `a` of its strength (0 to 1), its corners `r` points round.
fn see_through(cv: &mut Canvas, [x, y, w, h]: [f32; 4], r: f32, c: Color, a: f32) {
    cv.round_rect_alpha(st::rect(x, y, w, h), r * SCALE, c | 0xFF00_0000, a.clamp(0.0, 1.0));
}

/// A line sign `side` points square, centred on (cx, cy).
fn sign(cv: &mut Canvas, name: &str, cx: f32, cy: f32, side: f32, ink: Color) {
    fp::icon(cv, name, cx - side / 2.0, cy - side / 2.0, side, ink);
}

fn one(cv: &mut Canvas, f: &Typography, part: &Part, pressed: Pressed, t: f64) {
    let [x, y, w, h] = part.at;
    // (nothing of it in what is drawn now: no work)
    let whole = matches!(part.kind, Kind::Sheet | Kind::Glow { .. } | Kind::Confetti { .. });
    if !whole && !fp::bounds(x - 8.0, y - 8.0, w + 16.0, h + 16.0).touches(cv.clip()) {
        return;
    }
    match &part.kind {
        Kind::Name(text) => kit::name(cv, f, text, 0.0, y),
        Kind::NameLine(name, line) => kit::name_and_line(cv, f, name, line, y),
        Kind::Icon { icon, tone, on } => {
            let look = look_of(*tone);
            let (cx, cy, r) = pressed.circle(x + w / 2.0, y + h / 2.0, w.min(h) / 2.0);
            cv.circle(cx * SCALE, cy * SCALE, r * SCALE, st::pressed_fill(look.rest, look.down, pressed.tone));
            let mark = if *on { RED } else { look.ink };
            sign(cv, icon, cx, cy, 20.0 * (r / 22.0).min(1.3), mark);
            if *on {
                // struck through
                let a = 9.0 * (r / 22.0);
                cv.line((cx - a) * SCALE, (cy - a) * SCALE, (cx + a) * SCALE, (cy + a) * SCALE, 2.0 * SCALE, RED);
            }
        }
        Kind::Group { name, end } => {
            kit::group(cv, f, name, 0.0, y);
            if !end.is_empty() {
                kit::ends(cv, f, end, 0.0, y, p::SOFT);
            }
        }
        Kind::Chip { word, on } => {
            let (rest, down, words) = if *on { (st::KEY, st::KEY_PRESSED, st::ON_KEY) } else { (st::TILE, st::CHOSEN, p::INK) };
            let (gx, gy, gw, gh) = pressed.rect(x, y, w, h);
            cv.round_rect(st::rect(gx, gy, gw, gh), st::KEY_RADIUS * SCALE, st::pressed_fill(rest, down, pressed.tone));
            let s = [p::key_style(), p::body()].into_iter().find(|s| f.width(*s, word) <= w - 16.0).unwrap_or(p::body());
            f.label_mid(cv, s, &f.fit(s, word, w - 16.0), x, x + w, y + ((h - s.line) / 2.0).round(), words);
        }
        Kind::Key { word, tone, ring } => {
            let look = look_of(*tone);
            p::key_ground(cv, [x, y, w], st::FOOT_CORNER, look, pressed);
            let says = if *ring { Says::violet(word) } else { Says::word(word) };
            p::key_words(cv, f, [x, y, w], &says, look.ink, t, There::WHOLE);
        }
        Kind::Row { first, second, end } => {
            let (gx, gy, gw, gh) = pressed.rect(x, y, w, h);
            st::tile(cv, gx, gy, gw, gh, st::pressed_fill(st::TILE, st::PRESSED, pressed.tone));
            let end_w = if end.is_empty() { 0.0 } else { f.width(p::body(), end) + st::BESIDE };
            let room = w - 2.0 * st::IN - end_w;
            kit::lines(cv, f, [y, h], x + st::IN, room, &[(first, p::INK), (second, p::SOFT_TILE)]);
            if !end.is_empty() {
                f.label_end(cv, p::body(), end, x + w - st::IN, y + ((h - 20.0) / 2.0).round(), p::SOFT_TILE);
            }
        }
        Kind::Switch { first, second, on } => {
            st::tile(cv, x, y, w, h, st::pressed_fill(st::TILE, st::PRESSED, pressed.tone));
            let room = w - 2.0 * st::IN - kit::SWITCH[0] - st::BESIDE;
            kit::lines(cv, f, [y, h], x + st::IN, room, &[(first, p::INK), (second, p::SOFT_TILE)]);
            kit::switch(cv, x + w - st::END, y + h / 2.0, if *on { 1.0 } else { 0.0 }, pressed.grow.clamp(0.0, 1.0));
        }
        Kind::Text { lines, style: ty, ink: i, mid } => {
            let s = style(*ty);
            for (n, l) in lines.iter().enumerate() {
                let top = y + n as f32 * s.line;
                if *mid {
                    p::mid(cv, f, s, l, x + w / 2.0, top, ink(*i));
                } else {
                    f.label(cv, s, l, x, top, ink(*i));
                }
            }
        }
        Kind::Figure { value, counts } => kit::figure(cv, f, [value, ""], counts, x + w / 2.0 - 180.0, y),
        Kind::Stats(cells) => {
            st::tile(cv, x, y, w, h, st::TILE);
            let n = cells.len().max(1) as f32;
            let cell = w / n;
            let figure = p::thin(26.0, 32.0);
            for (i, (value, what)) in cells.iter().enumerate() {
                let cx = x + cell * (i as f32 + 0.5);
                let room = cell - 8.0;
                kit::large_mid(cv, f, figure, &f.fit(figure, value, room), cx, y + 14.0, p::INK);
                p::mid(cv, f, style(super::layout::Type::Small), &f.fit(style(super::layout::Type::Small), what, room), cx, y + 50.0, p::SOFT_TILE);
            }
        }
        Kind::Ring => ring::draw(cv, x + w / 2.0, y + h / 2.0, w, ring::Mode::Think, t, GREEN),
        Kind::Tile { glow } => {
            if *glow > 0.0 {
                see_through(cv, [x - 3.0, y - 3.0, w + 6.0, h + 6.0], st::ROW_RADIUS + 3.0, GREEN, *glow * 0.8);
            }
            let (gx, gy, gw, gh) = if part.hit.is_some() { pressed.rect(x, y, w, h) } else { (x, y, w, h) };
            st::tile(cv, gx, gy, gw, gh, st::pressed_fill(st::TILE, st::PRESSED, pressed.tone));
        }
        Kind::Bubble { lines, mine } => {
            let (fill, words) = if *mine { (st::KEY, WHITE) } else { (st::TILE, p::INK) };
            cv.round_rect(st::rect(x, y, w, h), 18.0 * SCALE, fill);
            let s = p::body();
            for (n, l) in lines.iter().enumerate() {
                f.label(cv, s, l, x + 14.0, y + 10.0 + n as f32 * s.line, words);
            }
        }
        Kind::Pill { word, tone } => {
            let (fill, a, words) = match tone {
                Tone::Green => (GREEN, 0.16, GREEN),
                Tone::Red => (RED, 0.14, RED),
                Tone::Dark => (st::KEY, 1.0, WHITE),
                Tone::Light => (st::PILL, 1.0, p::INK),
            };
            see_through(cv, [x, y, w, h], h / 2.0, fill, a);
            let s = style(super::layout::Type::Small);
            p::mid(cv, f, s, &f.fit(s, word, w - 12.0), x + w / 2.0, y + ((h - s.line) / 2.0).round(), words);
        }
        Kind::Dot(c) => cv.circle((x + w / 2.0) * SCALE, (y + h / 2.0) * SCALE, w / 2.0 * SCALE, *c),
        Kind::SetBox { word, mark } => {
            let (gx, gy, gw, gh) = pressed.rect(x, y, w, h);
            let (fill, words) = match mark {
                Mark::Open => (st::pressed_fill(GROUND_BOX, st::CHOSEN, pressed.tone), p::INK),
                Mark::Done => (st::pressed_fill(GREEN, 0xFF2E5E3B, pressed.tone), WHITE),
                Mark::Skipped => (st::pressed_fill(st::CHOSEN, st::PILL_DOWN, pressed.tone), p::SOFT),
            };
            cv.round_rect(st::rect(gx, gy, gw, gh), 10.0 * SCALE, fill);
            let s = style(super::layout::Type::Small);
            let sign = match mark {
                Mark::Open => None,
                Mark::Done => Some("check"),
                Mark::Skipped => Some("next"),
            };
            let word_w = f.width(s, word);
            // a box without words (the overview's marks) centres its sign
            let all = word_w + if sign.is_none() { 0.0 } else if word.is_empty() { 14.0 } else { 18.0 };
            let left = x + (w - all) / 2.0;
            if let Some(s) = sign {
                self::sign(cv, s, left + 7.0, y + h / 2.0, 14.0, words);
            }
            f.label(cv, s, word, left + all - word_w, y + ((h - s.line) / 2.0).round(), words);
        }
        Kind::Dial { share, words } => {
            let (cx, cy, r, width) = ((x + h / 2.0) * SCALE, (y + h / 2.0) * SCALE, (h / 2.0 - 3.0) * SCALE, 4.0 * SCALE);
            cv.ring(cx, cy, r, width, st::CHOSEN);
            arc(cv, cx, cy, r, width, *share, GREEN);
            let s = style(super::layout::Type::Small);
            f.label(cv, s, words, x + h + 6.0, y + ((h - s.line) / 2.0).round(), p::SOFT);
        }
        Kind::Glow { coach } => {
            // (0.15 s steps of a soft pulse, as the original's random glow)
            let step = (t / 0.15).floor();
            let wobble = ((step * 12.9898).sin() * 43758.5453).fract().abs() as f32;
            let a = if *coach { 0.25 + 0.35 * wobble } else { 0.2 + 0.25 * ((t * 5.0).sin() as f32 * 0.5 + 0.5) };
            let c = if *coach { GREEN } else { 0xFF3A7BD5 };
            for (i, band) in [12.0f32, 7.0, 3.0].iter().enumerate() {
                let a = a * (0.35 + 0.3 * i as f32);
                see_through(cv, [0.0, 0.0, 360.0, *band], 0.0, c, a);
                see_through(cv, [0.0, 800.0 - band, 360.0, *band], 0.0, c, a);
                see_through(cv, [0.0, *band, *band, 800.0 - 2.0 * band], 0.0, c, a);
                see_through(cv, [360.0 - band, *band, *band, 800.0 - 2.0 * band], 0.0, c, a);
            }
        }
        Kind::Skeleton => cv.round_rect(st::rect(x, y, w, h), h / 2.0 * SCALE, st::CHOSEN),
        Kind::Trophy => trophy(cv, x + w / 2.0, y, w),
        Kind::Confetti { start } => confetti(cv, t - start),
        Kind::Sheet => st::soft(cv, x, y, w, h, st::POP_CORNER, st::GROUND),
    }
}

/// An open set box is a little darker than a tile, so it reads as a box inside one.
const GROUND_BOX: Color = 0xFFE3E3E3;

/// An arc from the top, clockwise, `share` of the way round, in device pixels.
fn arc(cv: &mut Canvas, cx: f32, cy: f32, r: f32, width: f32, share: f32, c: Color) {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    let share = share.clamp(0.0, 1.0);
    if share <= 0.0 {
        return;
    }
    if share >= 0.999 {
        cv.ring(cx, cy, r, width, c);
        return;
    }
    let from = FRAC_PI_2 - share * TAU;
    if from < -PI {
        cv.arc(cx, cy, r, width, from + TAU, PI, c);
        cv.arc(cx, cy, r, width, -PI, FRAC_PI_2, c);
    } else {
        cv.arc(cx, cy, r, width, from, FRAC_PI_2, c);
    }
    for a in [FRAC_PI_2, from] {
        cv.circle(cx + r * a.cos(), cy - r * a.sin(), width / 2.0, c);
    }
}

/// A gold cup on a stem, `w` wide, its top at `y`.
fn trophy(cv: &mut Canvas, cx: f32, y: f32, w: f32) {
    let k = w / 96.0;
    let s = |v: f32| v * k;
    // handles
    cv.ring((cx - s(30.0)) * SCALE, (y + s(26.0)) * SCALE, s(13.0) * SCALE, s(6.0) * SCALE, GOLD);
    cv.ring((cx + s(30.0)) * SCALE, (y + s(26.0)) * SCALE, s(13.0) * SCALE, s(6.0) * SCALE, GOLD);
    // the cup
    cv.round_rect(st::rect(cx - s(30.0), y, s(60.0), s(30.0)), s(4.0) * SCALE, GOLD);
    cv.circle(cx * SCALE, (y + s(28.0)) * SCALE, s(30.0) * SCALE, GOLD);
    // the stem and the foot
    cv.fill(st::rect(cx - s(6.0), y + s(54.0), s(12.0), s(18.0)), GOLD);
    cv.round_rect(st::rect(cx - s(24.0), y + s(72.0), s(48.0), s(12.0)), s(3.0) * SCALE, GOLD);
    // a star on it
    sign(cv, "star", cx, y + s(26.0), s(26.0), WHITE);
}

/// 180 pieces that fall over the screen for four seconds, half a second after
/// the card came; each its own place, speed, sway and colour.
fn confetti(cv: &mut Canvas, since: f64) {
    const COLOURS: [Color; 6] = [0xFFFF3B30, 0xFFFF9500, 0xFFFFCC00, 0xFF34C759, 0xFF007AFF, 0xFFAF52DE];
    let t = since - 0.5;
    if !(0.0..4.5).contains(&t) {
        return;
    }
    for i in 0..180u32 {
        // (splitmix: each piece and each of its numbers its own)
        let h = |n: u32| {
            let mut z = (u64::from(i) << 8 | u64::from(n)).wrapping_add(0x9E37_79B9_7F4A_7C15);
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) % 10_000) as f32 / 10_000.0
        };
        let x = h(1) * 360.0 + (t as f32 * (1.5 + h(2) * 2.0) + h(3) * 6.0).sin() * 14.0;
        let y = -20.0 - h(4) * 240.0 + t as f32 * (160.0 + h(5) * 180.0);
        if !(-10.0..810.0).contains(&y) {
            continue;
        }
        let (pw, ph) = (4.0 + h(6) * 4.0, 6.0 + h(7) * 6.0);
        cv.fill(st::rect(x, y, pw, ph), COLOURS[(i % 6) as usize]);
    }
}
