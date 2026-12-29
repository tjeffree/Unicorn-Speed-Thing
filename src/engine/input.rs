//! Input. Everything that happens is stamped with the moment it happened, on threads that do
//! nothing else, so a press lands in the right game tick however long a frame takes to draw.

use crate::sim::Controls;
use crate::sim::tape::STEPS;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
pub use winit::keyboard::KeyCode;

/// Buttons by where they are, not what is printed on them. `South` is the lowest face button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Button {
    South,
    East,
    West,
    North,
    L1,
    R1,
    L2,
    R2,
    L3,
    R3,
    Select,
    Start,
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum What {
    /// Pressed or let go. Holding a key down is one press.
    Key(KeyCode, bool),
    /// A key held down, as often as Windows repeats it.
    Again(KeyCode),
    /// A letter typed, right after the key that did it. It repeats along with the key.
    Char(char),
    Pad(Button, bool),
    /// The left stick: right and down are positive.
    Stick(f32, f32),
    /// In window pixels.
    Mouse(f32, f32),
    /// The left button.
    Click(bool),
    Right(bool),
    Middle(bool),
    /// The mouse wheel, in notches: right and down are positive, down being towards whoever turns it.
    Wheel(f32, f32),
    /// Files were dropped on the window. [`dropped`] says which.
    Dropped,
    Focus(bool),
    Resize(u32, u32),
    Close,
}

#[derive(Debug, Clone, Copy)]
pub struct Happened {
    pub at: Instant,
    pub what: What,
}

/// Files dropped on the window that nobody has asked about yet. An event has no room for a path.
static DROPPED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Puts a file dropped on the window where [`dropped`] finds it. [`What::Dropped`] comes after it.
pub fn drop_file(path: PathBuf) {
    DROPPED.lock().unwrap_or_else(PoisonError::into_inner).push(path);
}

/// Takes every file dropped since last asked. Several dropped together come with an event each, so for the later ones
/// there may be nothing left. They wait however long it takes: whoever begins to listen should empty it first.
pub fn dropped() -> Vec<PathBuf> {
    std::mem::take(&mut *DROPPED.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The letters in what a key press typed. Enter, Tab and the like come as control characters, which are no letters.
pub fn letters(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().filter(|c| !c.is_control())
}

/// The things a player can do in a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Act {
    Left,
    Right,
    Down,
    Jump,
    Kick,
    Restart,
    Pause,
}

impl Act {
    pub const ALL: [Act; 7] = [Act::Left, Act::Right, Act::Down, Act::Jump, Act::Kick, Act::Restart, Act::Pause];

    pub fn name(self) -> &'static str {
        match self {
            Act::Left => "Left",
            Act::Right => "Right",
            Act::Down => "Down",
            Act::Jump => "Jump",
            Act::Kick => "Kick",
            Act::Restart => "Restart",
            Act::Pause => "Pause",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bindings {
    pub keys: BTreeMap<Act, Vec<KeyCode>>,
    pub pad: BTreeMap<Act, Vec<Button>>,
}

impl Default for Bindings {
    fn default() -> Self {
        use KeyCode as K;
        Self {
            keys: BTreeMap::from([
                (Act::Left, vec![K::KeyA, K::ArrowLeft]),
                (Act::Right, vec![K::KeyD, K::ArrowRight]),
                (Act::Down, vec![K::KeyS, K::ArrowDown]),
                (Act::Jump, vec![K::Space]),
                (Act::Kick, vec![K::ShiftLeft, K::ShiftRight]),
                (Act::Restart, vec![K::KeyR]),
                (Act::Pause, vec![K::Escape]),
            ]),
            pad: BTreeMap::from([
                (Act::Left, vec![Button::Left]),
                (Act::Right, vec![Button::Right]),
                (Act::Down, vec![Button::Down]),
                (Act::Jump, vec![Button::South]),
                (Act::Kick, vec![Button::West, Button::R1]),
                (Act::Restart, vec![Button::Select, Button::L3]),
                (Act::Pause, vec![Button::Start]),
            ]),
        }
    }
}

impl Bindings {
    fn acts<'a, T: PartialEq + Copy + 'a>(map: &'a BTreeMap<Act, Vec<T>>, t: T) -> impl Iterator<Item = Act> + 'a {
        map.iter().filter(move |(_, v)| v.contains(&t)).map(|(a, _)| *a)
    }

    /// Makes this the only key or button for `act`. If something else used it, that gets the old one.
    fn give<T: PartialEq + Copy>(map: &mut BTreeMap<Act, Vec<T>>, act: Act, t: T) {
        let old = map.insert(act, vec![t]).unwrap_or_default();
        for (a, v) in map.iter_mut() {
            if *a != act && v.contains(&t) {
                v.retain(|k| *k != t);
                if v.is_empty() {
                    v.extend(old.first().filter(|k| **k != t));
                }
            }
        }
    }

    pub fn bind_key(&mut self, act: Act, k: KeyCode) {
        Self::give(&mut self.keys, act, k);
    }

    pub fn bind_button(&mut self, act: Act, b: Button) {
        Self::give(&mut self.pad, act, b);
    }

    /// Fills in anything missing from an older or hand-edited file, so nobody is left stuck.
    pub fn complete(&mut self) {
        let d = Self::default();
        for (a, v) in d.keys {
            self.keys.entry(a).and_modify(|k| if k.is_empty() { *k = v.clone() }).or_insert(v);
        }
        for (a, v) in d.pad {
            self.pad.entry(a).and_modify(|k| if k.is_empty() { *k = v.clone() }).or_insert(v);
        }
    }

    pub fn label(&self, act: Act, on_pad: bool) -> String {
        let join = |v: Vec<String>| if v.is_empty() { "-".into() } else { v.join(" / ") };
        if on_pad {
            join(self.pad.get(&act).into_iter().flatten().map(|b| button_name(*b).into()).collect())
        } else {
            let mut names: Vec<String> = self.keys.get(&act).into_iter().flatten().map(|k| key_name(*k)).collect();
            names.dedup();
            join(names)
        }
    }

    /// The shortest useful name, for signs.
    pub fn short(&self, act: Act, on_pad: bool) -> String {
        let label = self.label(act, on_pad);
        label.split(" / ").next().unwrap_or("").to_string()
    }
}

pub fn button_name(b: Button) -> &'static str {
    match b {
        Button::South => "A",
        Button::East => "B",
        Button::West => "X",
        Button::North => "Y",
        Button::L1 => "LB",
        Button::R1 => "RB",
        Button::L2 => "LT",
        Button::R2 => "RT",
        Button::L3 => "Left stick press",
        Button::R3 => "Right stick press",
        Button::Select => "Back",
        Button::Start => "Start",
        Button::Up => "D-pad up",
        Button::Down => "D-pad down",
        Button::Left => "D-pad left",
        Button::Right => "D-pad right",
    }
}

pub fn key_name(k: KeyCode) -> String {
    let s = format!("{k:?}");
    match s.as_str() {
        "ShiftLeft" | "ShiftRight" => "Shift".into(),
        "ControlLeft" | "ControlRight" => "Ctrl".into(),
        "AltLeft" | "AltRight" => "Alt".into(),
        "ArrowLeft" => "Left arrow".into(),
        "ArrowRight" => "Right arrow".into(),
        "ArrowUp" => "Up arrow".into(),
        "ArrowDown" => "Down arrow".into(),
        "Escape" => "Esc".into(),
        _ => s.trim_start_matches("Key").trim_start_matches("Digit").to_string(),
    }
}

/// A stick has to lean this far to count, and speed grows from there to full speed well short of the
/// edge. Held 45 degrees off level a stick only reads 0.7, and nobody should be slower for that.
const STICK_DEAD: f32 = 0.2;
const STICK_FULL: f32 = 0.65;
/// Further for down: running with a stick held a little low must not turn jumps into blinks.
const STICK_DOWN: f32 = 0.5;

/// What the player's hands are doing, gathered between game ticks.
#[derive(Debug, Default)]
pub struct Hands {
    keys: Vec<KeyCode>,
    buttons: Vec<Button>,
    stick: (f32, f32),
    now: Controls,
    /// Restart or pause pressed since last asked.
    pub restart: bool,
    pub pause: bool,
    /// Which was used last, for what signs say.
    pub on_pad: bool,
    /// Everything held was already held on the way in from a menu or the level before, so none of it
    /// is the player's first press.
    pub stale: bool,
}

impl Hands {
    fn holding(&self, b: &Bindings, act: Act) -> bool {
        self.keys.iter().any(|k| b.keys.get(&act).is_some_and(|v| v.contains(k)))
            || self.buttons.iter().any(|k| b.pad.get(&act).is_some_and(|v| v.contains(k)))
    }

    pub fn feel(&mut self, what: What, b: &Bindings) {
        let pressed: Vec<Act> = match what {
            What::Key(k, true) if !self.keys.contains(&k) => {
                self.keys.push(k);
                self.on_pad = false;
                Bindings::acts(&b.keys, k).collect()
            }
            What::Pad(k, true) if !self.buttons.contains(&k) => {
                self.buttons.push(k);
                self.on_pad = true;
                Bindings::acts(&b.pad, k).collect()
            }
            What::Key(k, false) => {
                self.keys.retain(|h| *h != k);
                Vec::new()
            }
            What::Pad(k, false) => {
                self.buttons.retain(|h| *h != k);
                Vec::new()
            }
            What::Stick(x, y) => {
                let was = std::mem::replace(&mut self.stick, (x, y));
                // Pushed some way it was not already leaning.
                let pushed = |now: f32, was: f32, least: f32| now > least && was <= least;
                self.stale &= !(pushed(x, was.0, STICK_DEAD) || pushed(-x, -was.0, STICK_DEAD) || pushed(y, was.1, STICK_DOWN));
                self.on_pad |= x.abs().max(y.abs()) > 0.5;
                Vec::new()
            }
            What::Focus(false) => {
                self.let_go();
                Vec::new()
            }
            // Windows has just told us what was being held on the way back here.
            What::Focus(true) => {
                self.stale = true;
                return;
            }
            _ => return,
        };
        self.stale &= pressed.iter().all(|a| matches!(a, Act::Restart | Act::Pause));
        self.restart |= pressed.contains(&Act::Restart);
        self.pause |= pressed.contains(&Act::Pause);

        let (jump, kick) = (self.holding(b, Act::Jump), self.holding(b, Act::Kick));
        self.now.jump_pressed |= jump && !self.now.jump;
        self.now.jump_released |= !jump && self.now.jump;
        self.now.kick_pressed |= kick && !self.now.kick;
        (self.now.jump, self.now.kick) = (jump, kick);
        // In steps a recording can hold.
        let lean = |v: f32| (((v - STICK_DEAD) / (STICK_FULL - STICK_DEAD)).clamp(0.0, 1.0) as f64 * STEPS).round() / STEPS;
        let side = |act: Act, lean: f64| if self.holding(b, act) { 1.0 } else { lean };
        self.now.x = side(Act::Right, lean(self.stick.0)) - side(Act::Left, lean(-self.stick.0));
        self.now.down = self.holding(b, Act::Down) || self.stick.1 > STICK_DOWN;
    }

    /// Lets go of everything, as when the window loses the keyboard.
    pub fn let_go(&mut self) {
        self.keys.clear();
        self.buttons.clear();
        self.stick = (0.0, 0.0);
    }

    /// What to do this tick. A press and release that both fit in one tick are both reported.
    pub fn take(&mut self) -> Controls {
        let c = self.now;
        (self.now.jump_pressed, self.now.jump_released, self.now.kick_pressed) = (false, false, false);
        c
    }

    /// Forgets presses nobody asked for, so they cannot leak into play, and takes no notice of what
    /// is still held from them until something new is pressed.
    pub fn forget_presses(&mut self) {
        self.take();
        self.stale = true;
        (self.restart, self.pause) = (false, false);
    }
}

// ---------------------------------------------------------------- controllers

const SONY: u16 = 0x054C;
const NINTENDO: u16 = 0x057E;

/// Starts watching for controllers. Xbox-style pads are read directly about a thousand times a
/// second; the library used for the rest looks only every eight milliseconds.
pub fn watch_pads(to: Sender<Happened>) {
    // Which pads XInput has, one bit each, so the other thread can leave them alone.
    let direct = Arc::new(AtomicU32::new(0));
    #[cfg(windows)]
    {
        let (to, direct) = (to.clone(), direct.clone());
        let thread = std::thread::Builder::new().name("xinput".into());
        let _ = thread.spawn(move || xinput::watch(&to, &direct));
    }
    let thread = std::thread::Builder::new().name("pads".into());
    let _ = thread.spawn(move || watch_others(&to, &direct));
}

fn watch_others(to: &Sender<Happened>, direct: &AtomicU32) {
    let mut pads = match gilrs::Gilrs::new() {
        Ok(g) => g,
        Err(e) => {
            log::warn!("only Xbox-style controllers will work: {e}");
            return;
        }
    };
    let mut stick = (0.0, 0.0);
    loop {
        let Some(ev) = pads.next_event_blocking(Some(Duration::from_millis(250))) else { continue };
        let vendor = pads.gamepad(ev.id).vendor_id();
        if direct.load(Ordering::Relaxed) != 0 && !matches!(vendor, Some(SONY | NINTENDO)) {
            continue;
        }
        use gilrs::{Axis, Button as B, EventType as E};
        let button = |b| {
            Some(match b {
                B::South => Button::South,
                B::East => Button::East,
                B::West => Button::West,
                B::North => Button::North,
                B::LeftTrigger => Button::L1,
                B::RightTrigger => Button::R1,
                B::LeftTrigger2 => Button::L2,
                B::RightTrigger2 => Button::R2,
                B::LeftThumb => Button::L3,
                B::RightThumb => Button::R3,
                B::Select => Button::Select,
                B::Start => Button::Start,
                B::DPadUp => Button::Up,
                B::DPadDown => Button::Down,
                B::DPadLeft => Button::Left,
                B::DPadRight => Button::Right,
                _ => return None,
            })
        };
        let what = match ev.event {
            E::ButtonPressed(b, _) => button(b).map(|b| What::Pad(b, true)),
            E::ButtonReleased(b, _) => button(b).map(|b| What::Pad(b, false)),
            E::AxisChanged(axis @ (Axis::LeftStickX | Axis::LeftStickY), v, _) => {
                if axis == Axis::LeftStickX { stick.0 = v } else { stick.1 = -v }
                Some(What::Stick(stick.0, stick.1))
            }
            _ => None,
        };
        if let Some(what) = what
            && to.send(Happened { at: Instant::now(), what }).is_err()
        {
            return;
        }
    }
}

#[cfg(windows)]
mod xinput {
    use super::*;

    #[repr(C)]
    #[derive(Clone, Copy, Default, PartialEq)]
    struct Pad {
        buttons: u16,
        triggers: [u8; 2],
        left: [i16; 2],
        right: [i16; 2],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct State {
        packet: u32,
        pad: Pad,
    }

    #[link(name = "xinput1_4", kind = "raw-dylib")]
    unsafe extern "system" {
        fn XInputGetState(index: u32, state: *mut State) -> u32;
    }

    fn read(index: u32) -> Option<State> {
        let mut s = State::default();
        // SAFETY: `s` matches the layout of XINPUT_STATE and lives through the call.
        (unsafe { XInputGetState(index, &mut s) } == 0).then_some(s)
    }

    const BITS: [(u16, Button); 14] = [
        (0x0001, Button::Up),
        (0x0002, Button::Down),
        (0x0004, Button::Left),
        (0x0008, Button::Right),
        (0x0010, Button::Start),
        (0x0020, Button::Select),
        (0x0040, Button::L3),
        (0x0080, Button::R3),
        (0x0100, Button::L1),
        (0x0200, Button::R1),
        (0x1000, Button::South),
        (0x2000, Button::East),
        (0x4000, Button::West),
        (0x8000, Button::North),
    ];

    /// Everything that is different between two readings.
    fn changes(old: &Pad, new: &Pad) -> Vec<What> {
        let mut out = Vec::new();
        for (bit, b) in BITS {
            if (old.buttons ^ new.buttons) & bit != 0 {
                out.push(What::Pad(b, new.buttons & bit != 0));
            }
        }
        for (i, b) in [Button::L2, Button::R2].into_iter().enumerate() {
            let down = |p: &Pad| p.triggers[i] > 60;
            if down(old) != down(new) {
                out.push(What::Pad(b, down(new)));
            }
        }
        if old.left != new.left {
            let v = |i: usize| (new.left[i] as f32 / 32767.0).max(-1.0);
            out.push(What::Stick(v(0), -v(1)));
        }
        out
    }

    pub fn watch(to: &Sender<Happened>, direct: &AtomicU32) {
        let mut pads: [Option<State>; 4] = [None; 4];
        let mut look = Instant::now();
        let mut next = 0;
        loop {
            // Asking after a pad that is not there is slow, so look for new ones one at a time.
            if look <= Instant::now() {
                look = Instant::now() + Duration::from_millis(500);
                if pads[next].is_none() && read(next as u32).is_some() {
                    pads[next] = Some(State::default());
                    log::info!("controller {} connected", next + 1);
                }
                next = (next + 1) % pads.len();
            }
            let mut there = 0;
            for (i, pad) in pads.iter_mut().enumerate() {
                let Some(old) = pad else { continue };
                let now = read(i as u32);
                let new = now.unwrap_or_default();
                if now.is_none() || new.packet != old.packet {
                    let at = Instant::now();
                    for what in changes(&old.pad, &new.pad) {
                        if to.send(Happened { at, what }).is_err() {
                            return;
                        }
                    }
                }
                *pad = now;
                there |= (now.is_some() as u32) << i;
            }
            direct.store(there, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(if there == 0 { 100 } else { 1 }));
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn readings_become_presses() {
            let old = Pad { buttons: 0x1000, ..Default::default() };
            let new = Pad { buttons: 0x4000, triggers: [0, 200], left: [32767, -32768], ..Default::default() };
            let c = changes(&old, &new);
            assert!(c.contains(&What::Pad(Button::South, false)) && c.contains(&What::Pad(Button::West, true)));
            assert!(c.contains(&What::Pad(Button::R2, true)));
            assert!(c.contains(&What::Stick(1.0, 1.0)), "pushing the stick down is positive: {c:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hands(events: &[What]) -> Hands {
        let mut h = Hands::default();
        events.iter().for_each(|e| h.feel(*e, &Bindings::default()));
        h
    }

    #[test]
    fn a_tap_shorter_than_a_tick_still_counts() {
        let mut h = hands(&[What::Key(KeyCode::Space, true), What::Key(KeyCode::Space, false)]);
        let c = h.take();
        assert!(c.jump_pressed && c.jump_released && !c.jump);
        assert_eq!(h.take(), Controls::default());
    }

    #[test]
    fn a_second_key_for_the_same_thing_is_not_a_second_press() {
        let mut h = hands(&[What::Key(KeyCode::ShiftLeft, true)]);
        assert!(h.take().kick_pressed);
        h.feel(What::Key(KeyCode::ShiftRight, true), &Bindings::default());
        h.feel(What::Key(KeyCode::ShiftLeft, false), &Bindings::default());
        let c = h.take();
        assert!(c.kick && !c.kick_pressed);
    }

    #[test]
    fn opposite_directions_cancel() {
        let mut h = hands(&[What::Key(KeyCode::KeyA, true), What::Key(KeyCode::ArrowRight, true)]);
        assert_eq!(h.take().x, 0.0);
        h.feel(What::Key(KeyCode::KeyA, false), &Bindings::default());
        assert_eq!(h.take().x, 1.0);
    }

    #[test]
    fn a_stick_has_a_dead_middle_and_a_deliberate_down() {
        assert_eq!(hands(&[What::Stick(0.19, 0.4)]).take(), Controls::default());
        let c = hands(&[What::Stick(0.425, 0.6)]).take();
        assert!((c.x - 0.5).abs() < 1e-6 && c.down);
        // Anywhere within 45 degrees of level is as fast as a key.
        for degrees in [0.0f32, 20.0, -20.0, 44.0] {
            let (y, x) = degrees.to_radians().sin_cos();
            assert_eq!(hands(&[What::Stick(x, y)]).take().x, 1.0, "{degrees} degrees off level");
        }
        assert_eq!(hands(&[What::Stick(-1.0, 0.0)]).take().x, -1.0);
    }

    /// What only the level builder listens to goes unnoticed in a level: nothing is let go of, pressed or forgotten.
    #[test]
    fn typing_and_the_mouse_do_not_disturb_what_is_held() {
        let held = [What::Key(KeyCode::KeyD, true), What::Key(KeyCode::Space, true)];
        let others = [
            What::Again(KeyCode::KeyA),
            What::Again(KeyCode::Space),
            What::Again(KeyCode::KeyR),
            What::Again(KeyCode::Escape),
            What::Char('a'),
            What::Right(true),
            What::Right(false),
            What::Middle(true),
            What::Middle(false),
            What::Wheel(0.0, 1.0),
            What::Dropped,
        ];
        let mut h = hands(&held);
        h.take();
        (h.on_pad, h.stale) = (true, true);
        others.iter().for_each(|e| h.feel(*e, &Bindings::default()));
        assert!(h.on_pad && h.stale && !h.restart && !h.pause);
        assert_eq!(h.take(), Controls { x: 1.0, jump: true, ..Controls::default() });
    }

    #[test]
    fn only_letters_are_typed() {
        let typed = |s: &str| letters(s).collect::<String>();
        assert_eq!(typed("a"), "a");
        assert_eq!(typed(" "), " ");
        // An accent that does not fit the next letter comes together with it.
        assert_eq!(typed("\u{b4}x"), "\u{b4}x");
        for control in ["\r", "\t", "\u{8}", "\u{1b}", "\u{7f}", "\u{3}"] {
            assert_eq!(typed(control), "", "{control:?}");
        }
    }

    #[test]
    fn dropped_files_are_handed_over_once() {
        let files = [PathBuf::from("one.lvl"), PathBuf::from("two.lvl")];
        files.iter().cloned().for_each(drop_file);
        assert_eq!(dropped(), files);
        assert!(dropped().is_empty());
    }

    #[test]
    fn losing_the_window_lets_go() {
        let mut h = hands(&[What::Key(KeyCode::KeyD, true), What::Key(KeyCode::Space, true)]);
        h.take();
        h.feel(What::Focus(false), &Bindings::default());
        let c = h.take();
        assert!(c.x == 0.0 && !c.jump && c.jump_released);
    }

    #[test]
    fn rebinding_swaps_rather_than_losing_a_control() {
        let mut b = Bindings::default();
        b.bind_key(Act::Jump, KeyCode::KeyR);
        assert_eq!(b.keys[&Act::Jump], [KeyCode::KeyR]);
        assert_eq!(b.keys[&Act::Restart], [KeyCode::Space], "restart takes jump's old key");
        b.bind_button(Act::Kick, Button::South);
        assert_eq!(b.pad[&Act::Jump], [Button::West]);
        let text = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Bindings>(&text).unwrap(), b);
    }
}
