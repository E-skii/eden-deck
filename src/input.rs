//! Turns controller (and keyboard) events into the few actions the launcher understands.

use sdl2::{controller::{Axis, Button}, event::Event, keyboard::Keycode};
use std::collections::{HashMap, HashSet};

const STICK_PRESS: i16 = 20_000;
const STICK_RELEASE: i16 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Menu,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Accept,
    Settings,
    /// Open the menu for the highlighted game.
    Manage,
    Cancel,
}

#[derive(Default)]
pub struct Input {
    held: HashMap<u32, HashSet<Button>>,
    stick: HashMap<(u32, bool), i8>,
}

impl Input {
    pub fn button_down(&mut self, pad: u32, button: Button) -> Option<Action> {
        let held = self.held.entry(pad).or_default();
        let new = held.insert(button);
        let combo = matches!(button, Button::Back | Button::Start)
            && held.contains(&Button::Back)
            && held.contains(&Button::Start);
        if combo && new {
            // Start was part of the combination, so letting go of it must not open a game menu.
            held.remove(&Button::Start);
            return Some(Action::Menu);
        }
        match button {
            Button::Y => Some(Action::Settings),
            Button::DPadUp => Some(Action::Up),
            Button::DPadDown => Some(Action::Down),
            Button::DPadLeft => Some(Action::Left),
            Button::DPadRight => Some(Action::Right),
            Button::LeftShoulder => Some(Action::PageUp),
            Button::RightShoulder => Some(Action::PageDown),
            _ => None,
        }
    }

    /// Start waits for release to see whether Select joins it. A and B act on release, so the press is not carried into the game when it resumes.
    pub fn button_up(&mut self, pad: u32, button: Button) -> Option<Action> {
        let was_held = self.held.entry(pad).or_default().remove(&button);
        match button {
            Button::A if was_held => Some(Action::Accept),
            Button::B if was_held => Some(Action::Cancel),
            Button::Start if was_held => Some(Action::Manage),
            _ => None,
        }
    }

    /// Forget A/B presses made before the screen changed.
    pub fn clear_pending(&mut self) {
        for held in self.held.values_mut() {
            held.remove(&Button::A);
            held.remove(&Button::B);
            held.remove(&Button::Start);
        }
    }

    pub fn translate(&mut self, event: &Event) -> Option<Action> {
        match *event {
            Event::ControllerButtonDown { which, button, .. } => self.button_down(which, button),
            Event::ControllerButtonUp { which, button, .. } => self.button_up(which, button),
            Event::ControllerDeviceRemoved { which, .. } => {
                self.held.remove(&which);
                self.stick.retain(|key, _| key.0 != which);
                None
            }
            Event::ControllerAxisMotion { which, axis: axis @ (Axis::LeftX | Axis::LeftY), value, .. } => {
                let sideways = axis == Axis::LeftX;
                let direction = self.stick.entry((which, sideways)).or_default();
                if value.unsigned_abs() < STICK_RELEASE as u16 {
                    *direction = 0;
                } else if value.unsigned_abs() > STICK_PRESS as u16 && *direction != value.signum() as i8 {
                    *direction = value.signum() as i8;
                    return Some(match (sideways, value < 0) {
                        (false, true) => Action::Up,
                        (false, false) => Action::Down,
                        (true, true) => Action::Left,
                        (true, false) => Action::Right,
                    });
                }
                None
            }
            Event::KeyDown { keycode: Some(key), repeat: false, .. } => match key {
                Keycode::F1 => Some(Action::Menu),
                Keycode::F2 => Some(Action::Settings),
                Keycode::F3 | Keycode::Application => Some(Action::Manage),
                Keycode::Up => Some(Action::Up),
                Keycode::Down => Some(Action::Down),
                Keycode::Left => Some(Action::Left),
                Keycode::Right => Some(Action::Right),
                Keycode::PageUp => Some(Action::PageUp),
                Keycode::PageDown => Some(Action::PageDown),
                Keycode::Return | Keycode::KpEnter => Some(Action::Accept),
                Keycode::Escape => Some(Action::Cancel),
                _ => None,
            },
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_needs_select_and_start_together() {
        for (first, second) in [(Button::Back, Button::Start), (Button::Start, Button::Back)] {
            let mut input = Input::default();
            assert_eq!(input.button_down(0, first), None);
            assert_eq!(input.button_down(0, second), Some(Action::Menu));
            assert_eq!(input.button_down(0, Button::DPadDown), Some(Action::Down));
        }
        let mut input = Input::default();
        input.button_down(0, Button::Back);
        input.button_up(0, Button::Back);
        assert_eq!(input.button_down(0, Button::Start), None);
        assert_eq!(input.button_down(1, Button::Back), None, "two pads must not combine");
    }

    #[test]
    fn start_alone_manages_a_game() {
        let mut input = Input::default();
        input.button_down(0, Button::Start);
        assert_eq!(input.button_up(0, Button::Start), Some(Action::Manage));
        for (first, second) in [(Button::Back, Button::Start), (Button::Start, Button::Back)] {
            input.button_down(0, first);
            input.button_down(0, second);
            assert_eq!(input.button_up(0, Button::Start), None);
            input.button_up(0, Button::Back);
        }
    }

    #[test]
    fn stale_accept_is_dropped() {
        let mut input = Input::default();
        input.button_down(0, Button::A);
        input.clear_pending();
        assert_eq!(input.button_up(0, Button::A), None);
    }
}
