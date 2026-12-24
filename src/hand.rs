//! What one asks of a menu, with whatever one has in the hand: the keys, the
//! mouse or a gamepad. Any of them must do for everything, without the
//! others; so the menus ([`crate::menu`], [`crate::picker`]) never look at a
//! key or a button themselves, only at [`Asked`].

use bevy::{
    input::{
        InputSystems,
        mouse::{AccumulatedMouseScroll, MouseScrollUnit},
    },
    prelude::*,
    window::CursorOptions,
};

use crate::{controls::read_input, picker::Picker};

/// Held this long a direction goes on by itself, and then this often, s.
const FIRST: f32 = 0.38;
const AGAIN: f32 = 0.07;

/// What was used last: the menus say what to press on that.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Hand {
    #[default]
    Keys,
    Mouse,
    Pad(Make),
}

/// Whose gamepad it is: the same buttons at the same places, with other
/// things printed on them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Make {
    #[default]
    Xbox,
    PlayStation,
    Nintendo,
}

impl Make {
    fn of(pad: &Gamepad) -> Self {
        match pad.vendor_id() {
            Some(0x054c) => Make::PlayStation,
            Some(0x057e) => Make::Nintendo,
            // Most others copy it, print and all.
            _ => Make::Xbox,
        }
    }

    /// The four on the right: south, east, west, north.
    pub fn four(self) -> [&'static str; 4] {
        match self {
            Make::Xbox => ["A", "B", "X", "Y"],
            Make::PlayStation => ["×", "○", "□", "△"],
            Make::Nintendo => ["B", "A", "Y", "X"],
        }
    }

    /// The bumpers and the triggers: left, right, left, right.
    pub fn shoulders(self) -> [&'static str; 4] {
        match self {
            Make::Xbox => ["LB", "RB", "LT", "RT"],
            Make::PlayStation => ["L1", "R1", "L2", "R2"],
            Make::Nintendo => ["L", "R", "ZL", "ZR"],
        }
    }

    /// The two small ones in the middle.
    pub fn middle(self) -> [&'static str; 2] {
        match self {
            Make::Xbox => ["Back", "Start"],
            Make::PlayStation => ["Share", "Options"],
            Make::Nintendo => ["−", "+"],
        }
    }
}

/// What is asked for in this frame.
#[derive(Resource, Default, Debug)]
pub struct Asked {
    pub hand: Hand,
    /// One to the right, one down.
    pub step: IVec2,
    /// Only because it is still held: that stops at the ends.
    pub again: bool,
    pub go: bool,
    pub back: bool,
    /// Stop the drive, or go on with it.
    pub pause: bool,
    /// The gamepad's Start: off, whatever is picked.
    pub start: bool,
    /// Far on, or far back.
    pub leap: i32,
    /// Lines down, by the wheel.
    pub wheel: i32,
    pub cursor: Option<Vec2>,
    pub moved: bool,
    pub click: bool,
    held: IVec2,
    left: f32,
    /// A touchpad turns the wheel by parts of a line.
    part: f32,
}

impl Asked {
    /// Somebody has seen to it: nobody else hears of it.
    pub fn heard(&mut self) {
        *self = Asked { hand: self.hand, cursor: self.cursor, held: self.held, left: self.left, part: self.part, ..default() };
    }

    /// Something else is up now: what is still held must be let go first. A
    /// foot on the throttle does not run through the menu that opens.
    pub fn let_go(&mut self) {
        self.held = IVec2::ZERO;
    }

    /// A direction when it is pressed, and again and again while it is held.
    fn turn(&mut self, tapped: IVec2, held: IVec2, dt: f32) {
        (self.step, self.again) = (IVec2::ZERO, false);
        if tapped != IVec2::ZERO {
            (self.step, self.held, self.left) = (tapped, tapped, FIRST);
        } else if self.held != IVec2::ZERO && held == self.held {
            // One slow frame is not a long press.
            self.left -= dt.min(0.05);
            if self.left <= 0.0 {
                (self.step, self.again, self.left) = (self.held, true, AGAIN);
            }
        } else {
            self.held = IVec2::ZERO;
        }
    }
}

/// From one of `n` to another: a press goes round from the last to the
/// first, holding on stops there.
pub fn along(at: usize, by: i32, n: usize, again: bool) -> usize {
    let to = at as i32 + by;
    (if again { to.clamp(0, n as i32 - 1) } else { to.rem_euclid(n as i32) }) as usize
}

pub struct HandPlugin;

impl Plugin for HandPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Asked>().add_systems(PreUpdate, read.after(InputSystems).before(crate::picker::pick).before(read_input));
    }
}

/// Which way the stick points, if it does: clearly along one of the four.
fn pointing(stick: Vec2, before: IVec2) -> IVec2 {
    let v = stick.abs();
    match v.max_element() {
        far if far < 0.35 => IVec2::ZERO,
        far if far < 0.6 => before,
        _ if v.y > v.x => IVec2::new(0, -stick.y.signum() as i32),
        _ if v.x > 1.5 * v.y => IVec2::new(stick.x.signum() as i32, 0),
        _ => before,
    }
}

pub fn read(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    (mouse, scroll): (Res<ButtonInput<MouseButton>>, Res<AccumulatedMouseScroll>),
    mut windows: Query<(&Window, &mut CursorOptions)>,
    picker: Res<Picker>,
    mut asked: ResMut<Asked>,
    mut stick: Local<IVec2>,
) {
    use {GamepadButton as Pad, KeyCode as Key};
    let asked = &mut *asked;
    // Where names are typed, letters are letters.
    let typing = picker.open.is_some();
    let key = |all: &[Key]| all.iter().any(|k| keys.just_pressed(*k));
    let pad = |b: Pad| pads.iter().any(|p| p.just_pressed(b));

    let ways: [(IVec2, &[Key], &[Key], Pad); 4] = [
        (IVec2::X, &[Key::ArrowRight], &[Key::KeyD], Pad::DPadRight),
        (IVec2::NEG_X, &[Key::ArrowLeft], &[Key::KeyA], Pad::DPadLeft),
        (IVec2::Y, &[Key::ArrowDown], &[Key::KeyS], Pad::DPadDown),
        (IVec2::NEG_Y, &[Key::ArrowUp], &[Key::KeyW], Pad::DPadUp),
    ];
    let mut tapped = IVec2::ZERO;
    let mut held = IVec2::ZERO;
    for (way, arrows, letters, cross) in ways {
        let all = || arrows.iter().chain(if typing { &[][..] } else { letters });
        if all().any(|k| keys.just_pressed(*k)) || pad(cross) {
            tapped += way;
        }
        if all().any(|k| keys.pressed(*k)) || pads.iter().any(|p| p.pressed(cross)) {
            held += way;
        }
    }
    if keys.just_pressed(Key::Tab) {
        tapped.y += if keys.pressed(Key::ShiftLeft) || keys.pressed(Key::ShiftRight) { -1 } else { 1 };
    }
    // The stick counts once each time it points somewhere else.
    let tilt = pads.iter().map(|p| p.left_stick()).fold(Vec2::ZERO, |a, b| if b.length() > a.length() { b } else { a });
    let points = pointing(tilt, *stick);
    if points != *stick {
        tapped += points;
    }
    *stick = points;
    asked.turn(tapped.signum(), (held + points).signum(), time.delta_secs());

    asked.go = key(&[Key::Enter, Key::NumpadEnter]) || (!typing && key(&[Key::Space])) || pad(Pad::South);
    asked.start = pad(Pad::Start);
    asked.pause = key(&[Key::Escape]) || asked.start;
    asked.back = key(&[Key::Escape]) || (!typing && key(&[Key::Backspace])) || pad(Pad::East) || mouse.just_pressed(MouseButton::Right) || mouse.just_pressed(MouseButton::Back);
    asked.leap = (key(&[Key::PageDown]) || pad(Pad::RightTrigger)) as i32 - (key(&[Key::PageUp]) || pad(Pad::LeftTrigger)) as i32;

    asked.click = mouse.just_pressed(MouseButton::Left);
    asked.part -= scroll.delta.y * if scroll.unit == MouseScrollUnit::Pixel { 1.0 / 40.0 } else { 1.0 };
    asked.wheel = asked.part.trunc() as i32;
    asked.part = asked.part.fract();
    let cursor = windows.iter().find_map(|(w, _)| w.physical_cursor_position());
    // A mouse that lies still beside a menu picks nothing in it.
    asked.moved = cursor.is_some() && asked.cursor.is_some() && cursor != asked.cursor;
    asked.cursor = cursor;

    let before = asked.hand;
    if let Some(pad) = pads.iter().find(|p| p.digital().get_just_pressed().next().is_some() || p.left_stick().length().max(p.right_stick().length()) > 0.5) {
        asked.hand = Hand::Pad(Make::of(pad));
    } else if keys.get_just_pressed().next().is_some() {
        asked.hand = Hand::Keys;
    } else if asked.moved || asked.click || asked.wheel != 0 {
        asked.hand = Hand::Mouse;
    }
    // The arrow is there for the mouse only.
    if asked.hand != before {
        for (_, mut options) in &mut windows {
            options.visible = asked.hand == Hand::Mouse;
        }
    }
}

/// What the mouse points at, of all that can be pointed at: the smallest, as
/// a button is on a row, and a row on a panel.
pub fn under<T: Component + Copy>(cursor: Vec2, spots: &Query<(&T, &ComputedNode, &UiGlobalTransform)>) -> Option<T> {
    let there = spots.iter().filter(|(_, node, transform)| node.contains_point(**transform, cursor));
    there.min_by(|a, b| a.1.size().element_product().total_cmp(&b.1.size().element_product())).map(|(spot, ..)| *spot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_it_goes_on_and_stops_at_the_end() {
        let mut asked = Asked::default();
        let mut at = 0;
        let mut steps = 0;
        // A second and a half at 60 frames a second.
        for n in 0..90 {
            asked.turn(if n == 0 { IVec2::Y } else { IVec2::ZERO }, IVec2::Y, 1.0 / 60.0);
            steps += asked.step.y;
            at = if asked.step.y != 0 { along(at, asked.step.y, 8, asked.again) } else { at };
        }
        assert!((12..20).contains(&steps), "{steps}");
        assert_eq!(at, 7, "it does not go round");
        asked.turn(IVec2::Y, IVec2::Y, 1.0 / 60.0);
        assert_eq!(along(at, asked.step.y, 8, asked.again), 0, "a press does");
    }

    #[test]
    fn what_was_held_before_does_not_count() {
        let mut asked = Asked::default();
        asked.turn(IVec2::NEG_Y, IVec2::NEG_Y, 0.02);
        asked.let_go();
        for _ in 0..100 {
            asked.turn(IVec2::ZERO, IVec2::NEG_Y, 0.02);
            assert_eq!(asked.step, IVec2::ZERO);
        }
    }

    #[test]
    fn a_stick_points_one_way() {
        assert_eq!(pointing(Vec2::new(0.1, 0.9), IVec2::ZERO), IVec2::NEG_Y);
        assert_eq!(pointing(Vec2::new(-0.9, 0.2), IVec2::ZERO), IVec2::NEG_X);
        // In between it stays what it was; and it takes less to stay than to begin.
        assert_eq!(pointing(Vec2::new(0.7, 0.68), IVec2::ZERO), IVec2::ZERO);
        assert_eq!(pointing(Vec2::new(0.0, -0.45), IVec2::ZERO), IVec2::ZERO);
        assert_eq!(pointing(Vec2::new(0.0, -0.45), IVec2::Y), IVec2::Y);
    }
}
