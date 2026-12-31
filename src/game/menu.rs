//! Menus: buttons that work the same with keys, a controller or a mouse, and story text.

use crate::engine::art::Art;
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::engine::gfx::SCREEN;
use crate::engine::input::{Button as Pad, Happened, KeyCode, What};
use crate::engine::text::{Align, Face, LINE_GAP, Style, Type};

pub const PALE: Colour = Colour::hex(0xDCE4EE);
const TEXT: Colour = Colour(0.93, 0.96, 1.0, 1.0);
const RESTING: Colour = Colour(0.72, 0.78, 0.86, 1.0);
const FOCUS: Colour = Colour(0.84, 0.95, 0.39, 1.0);
pub const BUTTON_TEXT: f32 = 24.0;
pub const BUTTON_HEIGHT: f32 = 54.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    Left,
    Right,
}

/// What the player asked a menu for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ask<C> {
    Do(C),
    /// Left or right on a button that has a value.
    Adjust(C, i32),
    Back,
}

/// The buttons on screen, and which one is chosen. `C` is what a button stands for.
#[derive(Debug)]
pub struct Menu<C> {
    shown: Vec<(Area, C, bool)>,
    next: Vec<(Area, C, bool)>,
    /// Small buttons on top of the others, for the mouse alone: keys have keys of their own for those. The ones that are
    /// shown, and those drawn this frame.
    spots: [Vec<(Area, C)>; 2],
    pub focus: usize,
    mouse: (f32, f32),
    stick: (f32, f32),
}

impl<C: Copy> Default for Menu<C> {
    fn default() -> Self {
        Self { shown: Vec::new(), next: Vec::new(), spots: Default::default(), focus: 0, mouse: (-1.0, -1.0), stick: (0.0, 0.0) }
    }
}

impl<C: Copy> Menu<C> {
    /// Forgets the last page's buttons, choosing the nth of the next.
    pub fn turn_to(&mut self, focus: usize) {
        self.shown.clear();
        self.next.clear();
        self.spots = Default::default();
        self.focus = focus;
    }

    /// Swaps in the buttons drawn this frame.
    pub fn done(&mut self) {
        std::mem::swap(&mut self.shown, &mut self.next);
        self.next.clear();
        self.spots.swap(0, 1);
        self.spots[1].clear();
        self.focus = self.focus.min(self.shown.len().saturating_sub(1));
    }

    fn go(&mut self, m: Move) -> Option<Ask<C>> {
        let (from, command, has_value) = *self.shown.get(self.focus)?;
        if has_value && matches!(m, Move::Left | Move::Right) {
            return Some(Ask::Adjust(command, if m == Move::Left { -1 } else { 1 }));
        }
        let (x, y) = from.middle();
        // The nearest that way, preferring ones straight ahead.
        let cost = |a: &Area| {
            let (dx, dy) = (a.middle().0 - x, a.middle().1 - y);
            let (ahead, aside) = match m {
                Move::Up => (-dy, dx),
                Move::Down => (dy, dx),
                Move::Left => (-dx, dy),
                Move::Right => (dx, dy),
            };
            // Sideways, whatever is in the same row comes before all that is not, however far along it is.
            let row = a.y < from.y + from.h && from.y < a.y + a.h;
            let astray = matches!(m, Move::Left | Move::Right) && !row;
            (ahead > 1.0).then_some((astray, ahead + aside.abs() * 2.0))
        };
        let all = self.shown.iter().enumerate();
        let best = all.filter_map(|(i, b)| Some((cost(&b.0)?, i))).min_by(|((a, x), _), ((b, y), _)| a.cmp(b).then(x.total_cmp(y)));
        if let Some((_, i)) = best {
            self.focus = i;
        }
        None
    }

    /// What the button being pointed at does.
    pub fn focused(&self) -> Option<C> {
        self.shown.get(self.focus).map(|b| b.1)
    }

    fn chosen(&self) -> Option<Ask<C>> {
        self.focused().map(Ask::Do)
    }

    /// `area` is where the virtual screen sits in the window.
    pub fn hear(&mut self, h: &Happened, area: (f32, f32, f32, f32)) -> Option<Ask<C>> {
        use KeyCode as K;
        match h.what {
            What::Key(k, true) => match k {
                K::ArrowUp | K::KeyW => self.go(Move::Up),
                K::ArrowDown | K::KeyS => self.go(Move::Down),
                K::ArrowLeft | K::KeyA => self.go(Move::Left),
                K::ArrowRight | K::KeyD => self.go(Move::Right),
                K::Enter | K::NumpadEnter | K::Space => self.chosen(),
                K::Escape => Some(Ask::Back),
                _ => None,
            },
            What::Pad(b, true) => match b {
                Pad::Up => self.go(Move::Up),
                Pad::Down => self.go(Move::Down),
                Pad::Left => self.go(Move::Left),
                Pad::Right => self.go(Move::Right),
                Pad::South => self.chosen(),
                Pad::East => Some(Ask::Back),
                _ => None,
            },
            What::Stick(x, y) => {
                let was = std::mem::replace(&mut self.stick, (x, y));
                let crossed = |a: f32, b: f32| (b.abs() > 0.5 && a.abs() <= 0.5).then_some(b > 0.0);
                match (crossed(was.0, x), crossed(was.1, y)) {
                    (_, Some(down)) => self.go(if down { Move::Down } else { Move::Up }),
                    (Some(right), _) => self.go(if right { Move::Right } else { Move::Left }),
                    _ => None,
                }
            }
            What::Mouse(x, y) => {
                self.mouse = ((x - area.0) * SCREEN.0 / area.2, (y - area.1) * SCREEN.1 / area.3);
                if let Some(i) = self.under_mouse() {
                    self.focus = i;
                }
                None
            }
            What::Click(true) => {
                if let Some(spot) = self.spots[0].iter().find(|s| s.0.has(self.mouse.0, self.mouse.1)) {
                    return Some(Ask::Do(spot.1));
                }
                self.focus = self.under_mouse()?;
                self.chosen()
            }
            _ => None,
        }
    }

    /// Where the button that does this is, if there is one.
    pub fn place_of(&self, is: impl Fn(&C) -> bool) -> Option<Area> {
        self.shown.iter().find(|b| is(&b.1)).map(|b| b.0)
    }

    fn under_mouse(&self) -> Option<usize> {
        self.shown.iter().position(|b| b.0.has(self.mouse.0, self.mouse.1))
    }
}

/// Everything needed to draw a page.
pub struct Pen<'a, C> {
    pub canvas: &'a mut Canvas,
    pub text: &'a mut Type,
    pub art: &'a Art,
    pub menu: &'a mut Menu<C>,
}

impl<C: Copy> Pen<'_, C> {
    pub fn panel(&mut self, a: Area) {
        self.canvas.panel(&self.art.get("ui/kenney/panel"), a, 18.0, RESTING);
    }

    /// An empty button. Returns whether it is the chosen one.
    pub fn frame(&mut self, a: Area, command: C, has_value: bool) -> bool {
        let chosen = self.menu.next.len() == self.menu.focus;
        self.menu.next.push((a, command, has_value));
        self.canvas.panel(&self.art.get("ui/kenney/panel"), a, 18.0, if chosen { Colour::WHITE } else { RESTING });
        if chosen {
            self.canvas.outline(a.grow(3.0), 8.0, 4.0, FOCUS);
        }
        chosen
    }

    /// A button that looks like whatever is drawn there. Returns whether it is the chosen one.
    pub fn place(&mut self, a: Area, command: C) -> bool {
        self.menu.next.push((a, command, false));
        self.menu.next.len() == self.menu.focus + 1
    }

    /// A small button for the mouse alone, on top of one that is chosen. Returns whether the mouse is on it.
    pub fn spot(&mut self, a: Area, command: C) -> bool {
        self.menu.spots[1].push((a, command));
        a.has(self.menu.mouse.0, self.menu.mouse.1)
    }

    pub fn button(&mut self, a: Area, label: &str, command: C) {
        let chosen = self.frame(a, command, false);
        self.label(a, label, Style::new(BUTTON_TEXT, if chosen { Colour::WHITE } else { TEXT }));
    }

    /// A button with a value to its right.
    pub fn setting(&mut self, a: Area, label: &str, value: &str, command: C, adjusts: bool) {
        let chosen = self.frame(a, command, adjusts);
        let colour = if chosen { Colour::WHITE } else { TEXT };
        let style = Style::new(BUTTON_TEXT, colour);
        let y = a.middle().1 - self.text.line_height(Face::Title, BUTTON_TEXT) / 2.0;
        self.text.line(self.canvas, label, a.x + 24.0, y, Align::Left, style);
        let value = if chosen && adjusts { format!("‹  {value}  ›") } else { value.to_string() };
        // In the title font R looks like A and X like H, which will not do for the names of keys.
        let style = style.face(Face::Strong);
        let y = a.middle().1 - self.text.line_height(Face::Strong, BUTTON_TEXT) / 2.0;
        self.text.line(self.canvas, &value, a.x + a.w - 24.0, y, Align::Right, style);
    }

    /// One line in the middle of a box.
    pub fn label(&mut self, a: Area, words: &str, style: Style) {
        let (x, y) = a.middle();
        let y = y - self.text.line_height(style.face, style.size) / 2.0;
        self.text.line(self.canvas, words, x, y, Align::Centre, style);
    }

    /// Lines around the middle of the screen. Returns their height.
    pub fn words(&mut self, words: &str, y: f32, style: Style) -> f32 {
        self.text.lines(self.canvas, words, SCREEN.0 / 2.0, y, Align::Centre, style)
    }

    /// Draws a stack from the top down with `draw`, which returns its height, then moves it so it
    /// sits in the middle of the screen.
    pub fn in_the_middle(&mut self, draw: impl FnOnce(&mut Self) -> f32) {
        let (first, buttons) = (self.canvas.quads.len(), self.menu.next.len());
        let height = draw(self);
        // Whole pixels, so text stays sharp.
        let down = ((SCREEN.1 - height) / 2.0).round().max(20.0);
        for q in &mut self.canvas.quads[first..] {
            q.centre[1] += down;
        }
        for b in &mut self.menu.next[buttons..] {
            b.0.y += down;
        }
    }
}

/// A word and its colour.
type Word = (String, Colour);

/// Breaks marked-up story text into lines no wider than `wide`.
pub fn story_lines(text: &Type, marked: &str, style: Style, wide: f32) -> Vec<Vec<Word>> {
    let mut lines: Vec<Vec<Word>> = vec![Vec::new()];
    let mut colours = vec![style.colour];
    let mut width = 0.0;
    let space = text.width(style, " ");
    let mut rest = marked;
    while !rest.is_empty() {
        if let Some(tag) = rest.strip_prefix('[')
            && let Some(end) = tag.find(']')
        {
            match &tag[..end] {
                "/color" => drop((colours.len() > 1).then(|| colours.pop())),
                t => colours.extend(t.strip_prefix("color=").and_then(Colour::parse)),
            }
            rest = &tag[end + 1..];
            continue;
        }
        let end = rest.find(['[', '\n']).unwrap_or(rest.len()).max(1);
        if rest.starts_with('\n') {
            lines.push(Vec::new());
            width = 0.0;
            rest = &rest[1..];
            continue;
        }
        for word in rest[..end].split(' ').filter(|w| !w.is_empty()) {
            let w = text.width(style, word);
            if width > 0.0 && width + space + w > wide {
                lines.push(Vec::new());
                width = 0.0;
            }
            width += w + if width > 0.0 { space } else { 0.0 };
            if let (Some(line), Some(c)) = (lines.last_mut(), colours.last()) {
                line.push((word.to_string(), *c));
            }
        }
        rest = &rest[end..];
    }
    lines
}

/// Draws story text around a line down the page, this clearly.
pub fn tell(canvas: &mut Canvas, text: &mut Type, lines: &[Vec<Word>], (middle, y): (f32, f32), fade: f32, style: Style) {
    let step = text.line_height(style.face, style.size) + LINE_GAP;
    let space = text.width(style, " ");
    for (i, line) in lines.iter().enumerate() {
        let wide: f32 = line.iter().map(|w| text.width(style, &w.0) + space).sum::<f32>() - space;
        let mut x = middle - wide / 2.0;
        for (word, colour) in line {
            x += text.line(canvas, word, x, y + i as f32 * step, Align::Left, Style { colour: colour.fade(fade), ..style }) + space;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn menu() -> Menu<u8> {
        let mut m = Menu::default();
        // Two columns of two, then one wide button with a value.
        for (i, (x, y)) in [(0.0, 0.0), (200.0, 0.0), (0.0, 100.0), (200.0, 100.0), (100.0, 200.0)].into_iter().enumerate() {
            m.next.push((Area::new(x, y, 150.0, 50.0), i as u8, i == 4));
        }
        m.done();
        m
    }

    fn hear(m: &mut Menu<u8>, what: What) -> Option<Ask<u8>> {
        m.hear(&Happened { at: Instant::now(), what }, (0.0, 0.0, 1920.0, 1080.0))
    }

    #[test]
    fn keys_go_where_they_point() {
        let mut m = menu();
        for (k, to) in [(KeyCode::ArrowRight, 1), (KeyCode::KeyS, 3), (KeyCode::ArrowLeft, 2), (KeyCode::ArrowUp, 0), (KeyCode::ArrowUp, 0)] {
            hear(&mut m, What::Key(k, true));
            assert_eq!(m.focus, to, "{k:?}");
        }
        assert_eq!(hear(&mut m, What::Key(KeyCode::Enter, true)), Some(Ask::Do(0)));
        m.focus = 4;
        assert_eq!(hear(&mut m, What::Pad(Pad::Right, true)), Some(Ask::Adjust(4, 1)));
        assert_eq!(hear(&mut m, What::Key(KeyCode::Escape, true)), Some(Ask::Back));
    }

    #[test]
    fn sideways_stays_in_the_row() {
        let mut m = Menu::default();
        // Two wide buttons, and under them a tile that is nearer to the first than the second is.
        for (i, (x, y, w)) in [(0.0, 0.0, 400.0), (420.0, 0.0, 400.0), (240.0, 60.0, 100.0)].into_iter().enumerate() {
            m.next.push((Area::new(x, y, w, 50.0), i as u8, false));
        }
        m.done();
        for (k, to) in [(KeyCode::ArrowRight, 1), (KeyCode::ArrowLeft, 0), (KeyCode::ArrowDown, 2), (KeyCode::ArrowRight, 1)] {
            hear(&mut m, What::Key(k, true));
            assert_eq!(m.focus, to, "{k:?}");
        }
    }

    #[test]
    fn a_held_stick_moves_once() {
        let mut m = menu();
        hear(&mut m, What::Stick(0.0, 0.9));
        hear(&mut m, What::Stick(0.0, 1.0));
        assert_eq!(m.focus, 2);
        hear(&mut m, What::Stick(0.0, 0.0));
        hear(&mut m, What::Stick(0.0, 0.8));
        assert_eq!(m.focus, 4);
    }

    #[test]
    fn the_mouse_only_presses_what_it_is_over() {
        let mut m = menu();
        hear(&mut m, What::Mouse(250.0, 120.0));
        assert_eq!(m.focus, 3);
        assert_eq!(hear(&mut m, What::Click(true)), Some(Ask::Do(3)));
        hear(&mut m, What::Mouse(900.0, 900.0));
        assert_eq!(hear(&mut m, What::Click(true)), None);
    }

    #[test]
    fn a_spot_is_pressed_and_not_what_is_under_it() {
        let mut m = menu();
        m.spots[1].push((Area::new(220.0, 110.0, 20.0, 20.0), 9));
        m.next = m.shown.clone();
        m.done();
        hear(&mut m, What::Mouse(230.0, 120.0));
        assert_eq!((m.focus, hear(&mut m, What::Click(true))), (3, Some(Ask::Do(9))));
        hear(&mut m, What::Mouse(280.0, 120.0));
        assert_eq!(hear(&mut m, What::Click(true)), Some(Ask::Do(3)));
        hear(&mut m, What::Mouse(230.0, 120.0));
        m.turn_to(0);
        assert_eq!(hear(&mut m, What::Click(true)), None, "it went with its page");
    }

    #[test]
    fn story_text_wraps_and_keeps_its_colours() {
        let text = Type::default();
        let style = Style::new(26.0, Colour::WHITE).face(Face::Body);
        let lines = story_lines(&text, "[center][color=#ff0000]One two[/color]\n\nthree four five six seven[/center]", style, 200.0);
        assert_eq!(lines[0][1], ("two".into(), Colour::hex(0xff0000)));
        assert!(lines[1].is_empty());
        assert_eq!(lines[2][0], ("three".into(), Colour::WHITE));
        assert!(lines.len() > 3, "wraps");
        assert!(lines.iter().all(|l| l.iter().map(|w| text.width(style, &w.0)).sum::<f32>() <= 200.0));
    }
}
