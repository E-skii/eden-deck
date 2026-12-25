//! Mouse (and touchscreen) control: pointing highlights, clicking presses A.

use crate::{dashboard::TABS, input::Action, signin, ui::{Hit, Painter}, App, Screen};
use sdl2::{event::Event, mouse::MouseButton};

impl App {
    /// The action a mouse event amounts to, after moving the highlight to what it points at.
    pub fn mouse(&mut self, event: &Event, painter: &Painter) -> Option<Action> {
        match *event {
            Event::MouseMotion { x, y, .. } => {
                // Cards and file lists scroll to the highlight, so they would run away from
                // a pointer that only hovers. They are highlighted when clicked instead.
                match painter.hit(x, y)? {
                    Hit::Card(_) | Hit::Entry(_) => {}
                    // A passing pointer must not take typing away from a text box.
                    _ if self.screen == Screen::SignIn => {}
                    hit => self.point(hit),
                }
                None
            }
            Event::MouseButtonUp { mouse_btn: MouseButton::Left, x, y, .. } => {
                let hit = painter.hit(x, y)?;
                if let Hit::Tab(i) = hit {
                    self.dashboard.open(TABS[i]);
                    return None;
                }
                self.point(hit);
                // Clicking a text box only puts the cursor there; Enter is what moves on.
                if self.screen == Screen::SignIn && matches!(hit, Hit::Button(signin::USER | signin::TOKEN)) {
                    return None;
                }
                Some(match hit {
                    Hit::Arrow { forward: true } => Action::Right,
                    Hit::Arrow { forward: false } => Action::Left,
                    _ => Action::Accept,
                })
            }
            // Right click manages a game, and goes back anywhere else.
            Event::MouseButtonUp { mouse_btn: MouseButton::Right, x, y, .. } => match painter.hit(x, y) {
                Some(hit @ Hit::Card(_)) => {
                    self.point(hit);
                    Some(Action::Manage)
                }
                _ => Some(Action::Cancel),
            },
            Event::MouseWheel { y, .. } if y != 0 => {
                let sideways = self.screen == Screen::Home && !self.home.library;
                Some(match (sideways, y > 0) {
                    (true, true) => Action::Left,
                    (true, false) => Action::Right,
                    (false, true) => Action::Up,
                    (false, false) => Action::Down,
                })
            }
            _ => None,
        }
    }
}
