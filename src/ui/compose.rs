//! Typed chat's field: "Message Trainer...", written on the system's own
//! keyboard (violet::keyboard), its return key saying "send". While the
//! keyboard is down the field stands at the foot beside the round key (the
//! call key when empty, a send arrow with text in it); while it is up the
//! field rides on it and the call key hides (appendix A106).
use std::time::{Duration, Instant};
use violet::{
    faceplate::{kit, studio as st, Typography, SCALE},
    keyboard::{Key, Keyboard},
    select::Field,
    Canvas, Fonts, Rect,
};

/// A message may be this long (bytes).
const MOST: usize = 2000;
pub const HINT: &str = "Message Trainer...";
/// The round key beside the field, and the gap between them.
pub const KEY: f32 = st::SEARCH_H;
const BESIDE: f32 = 8.0;

pub struct Compose {
    pub typed: String,
    field: Field,
    keys: Keyboard,
    fonts: Option<Fonts>,
    /// The keyboard has the finger that is down.
    on_keys: bool,
    /// The field has it.
    on_field: bool,
}

impl Default for Compose {
    fn default() -> Self {
        Compose::new()
    }
}

impl Compose {
    pub fn new() -> Compose {
        let field = Field::new(MOST);
        field.awake(false);
        let mut keys = Keyboard::with_action("send").without_emoji();
        keys.gone();
        Compose { typed: String::new(), field, keys, fonts: None, on_keys: false, on_field: false }
    }

    /// Whether the keyboard is up (or on its way).
    pub fn up(&self) -> bool {
        self.keys.in_view()
    }

    /// The field's top, in points.
    pub fn top(&self, foot: f32) -> f32 {
        if self.keys.in_view() {
            self.keys.top() - st::SEARCH_H - BESIDE
        } else {
            foot + (st::KEY_H - st::SEARCH_H) / 2.0
        }
    }

    /// Where the field stands: x, y, width (the round key beside it when the keyboard is down).
    pub fn at(&self, foot: f32) -> [f32; 3] {
        let w = if self.keys.in_view() { kit::W } else { kit::W - KEY - BESIDE };
        [st::EDGE, self.top(foot), w]
    }

    /// Where the round key stands (x, y, side), or None while the keyboard is up.
    pub fn key_at(&self, foot: f32) -> Option<[f32; 4]> {
        (!self.keys.in_view()).then(|| [360.0 - st::EDGE - KEY, self.top(foot), KEY, KEY])
    }

    pub fn draw(&mut self, cv: &mut Canvas, f: &Typography, foot: f32) {
        let at = self.at(foot);
        self.field.dark(violet::faceplate::look().settings.dark_appearance());
        let typed = self.typed.clone();
        self.field.around(cv, f, &typed, |cv| kit::field(cv, f, at, "", HINT, &typed, kit::Writes::Field));
        if self.keys.in_view() {
            let fonts = self.fonts.get_or_insert_with(Fonts::faceplate);
            self.keys.draw(cv, fonts);
        }
    }

    /// A touch, in device pixels. Some: it was the keyboard's or the field's,
    /// with the message when send was pressed.
    pub fn touch(&mut self, kind: u16, x: i32, y: i32, foot: f32) -> Option<Option<String>> {
        use violet::device::{TOUCH_DOWN, TOUCH_UP};
        if self.on_keys || kind == TOUCH_DOWN && self.keys.in_view() && y as f32 >= self.keys.top() * SCALE {
            self.on_keys = kind != TOUCH_UP;
            let typed = self.typed.clone();
            let keys = self.keys.touch(kind, x, y, &typed);
            let sent = keys.into_iter().filter_map(|k| self.input(k)).last();
            return Some(sent);
        }
        let (px, py) = (x as f32 / SCALE, y as f32 / SCALE);
        let [fx, fy, fw] = self.at(foot);
        let on = (fx..fx + fw).contains(&px) && (fy..fy + st::SEARCH_H).contains(&py);
        if kind == TOUCH_DOWN {
            self.on_field = on;
        }
        if !self.on_field {
            return None;
        }
        if kind == TOUCH_UP {
            self.on_field = false;
        }
        if kind == TOUCH_DOWN && !self.typed.is_empty() && kit::clears(fx, fw, px) {
            self.typed.clear();
            self.field.clear();
            return Some(None);
        }
        let did = self.field.touch(&mut self.typed, kind, px, py).is_some();
        if kind == TOUCH_UP && !self.keys.in_view() {
            self.open();
        }
        did.then_some(None).or(Some(None))
    }

    /// The keyboard comes up, the caret at the end.
    pub fn open(&mut self) {
        self.field.at_end();
        self.field.awake(true);
        self.keys.show();
    }

    /// The keyboard goes down.
    pub fn close(&mut self) {
        self.field.awake(false);
        self.keys.hide();
    }

    /// What was typed, taken (the field is empty after).
    pub fn take(&mut self) -> Option<String> {
        let text = self.typed.trim().to_string();
        if text.is_empty() {
            return None;
        }
        self.typed.clear();
        self.field.clear();
        Some(text)
    }

    /// A key. The message, when send was pressed with something in the field.
    pub fn input(&mut self, key: Key) -> Option<String> {
        if key == Key::Go {
            return self.take();
        }
        self.field.press(&mut self.keys, key, &mut self.typed, MOST);
        None
    }

    /// One frame further. (true: draw again, the message when send came from a key held down)
    pub fn step(&mut self, now: Instant) -> (bool, Option<String>) {
        let rises = self.keys.moving();
        if rises {
            self.keys.advance(now);
        }
        let (keys, redraw) = self.keys.tick();
        let typed = !keys.is_empty();
        let sent = keys.into_iter().filter_map(|k| self.input(k)).last();
        (self.field.step(&self.typed, &self.keys) || rises || redraw || typed, sent)
    }

    pub fn moving(&self) -> bool {
        self.keys.moving() || self.field.moving()
    }

    pub fn wait(&self) -> Option<Duration> {
        let tick = self.keys.next_tick().map(|at| at.saturating_duration_since(Instant::now()));
        [tick, Some(self.field.wait())].into_iter().flatten().min()
    }

    /// Where only the caret is another than was drawn.
    pub fn lives(&self) -> Option<Rect> {
        self.field.lives(&self.typed).into_iter().reduce(|a, b| a.union(b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_takes_what_was_typed_and_empties_the_field() {
        let mut c = Compose::new();
        c.open();
        for ch in "Leg day?".chars() {
            assert_eq!(c.input(if ch == ' ' { Key::Space } else { Key::Typed(ch) }), None);
        }
        assert_eq!(c.typed, "Leg day?");
        assert_eq!(c.input(Key::Go).as_deref(), Some("Leg day?"));
        assert!(c.typed.is_empty());
        assert_eq!(c.input(Key::Go), None, "nothing to send");
    }
}
