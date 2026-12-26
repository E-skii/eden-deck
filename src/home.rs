//! Controller movement on the home screen (game row, dock, corner button) and in the library grid.

use crate::input::Action;

pub const LIBRARY_COLUMNS: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockButton {
    Library,
    Settings,
    Rescan,
    Update,
    OpenEden,
    Exit,
}

pub fn dock(playing: bool) -> &'static [DockButton] {
    use DockButton::*;
    // Eden's own window can only be opened when nothing is running.
    if playing { &[Library, Settings, Rescan, Update, Exit] } else { &[Library, Settings, OpenEden, Rescan, Update, Exit] }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Focus {
    #[default]
    Games,
    Dock(usize),
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HomeChoice {
    Game(usize),
    Dock(DockButton),
    Settings,
}

#[derive(Default)]
pub struct Home {
    pub selected: usize,
    pub focus: Focus,
    pub library: bool,
}

impl Home {
    pub fn handle(&mut self, action: Action, count: usize, playing: bool) -> Option<HomeChoice> {
        let buttons = dock(playing);
        let last = count.saturating_sub(1);
        self.selected = self.selected.min(last);
        if let Focus::Dock(i) = self.focus {
            self.focus = Focus::Dock(i.min(buttons.len() - 1));
        }
        if count == 0 && self.focus == Focus::Games {
            self.focus = Focus::Dock(0);
        }
        match (action, self.focus) {
            (Action::Settings, _) | (Action::Accept, Focus::Settings) => return Some(HomeChoice::Settings),
            (Action::Cancel, _) => self.library = false,
            (Action::Accept, Focus::Games) => return Some(HomeChoice::Game(self.selected)),
            (Action::Accept, Focus::Dock(i)) => return Some(HomeChoice::Dock(buttons[i])),
            (Action::Down, Focus::Settings) => self.focus = Focus::Games,
            (Action::Up, Focus::Dock(_)) if count > 0 => self.focus = Focus::Games,
            (Action::Left, Focus::Dock(i)) => self.focus = Focus::Dock(i.saturating_sub(1)),
            (Action::Right, Focus::Dock(i)) => self.focus = Focus::Dock((i + 1).min(buttons.len() - 1)),
            (Action::Left, Focus::Games) => self.selected = self.selected.saturating_sub(1),
            (Action::Right, Focus::Games) => self.selected = (self.selected + 1).min(last),
            (_, Focus::Games) if self.library => self.grid(action, last),
            (Action::Up, Focus::Games) => self.focus = Focus::Settings,
            (Action::Down, Focus::Games) => self.focus = Focus::Dock(0),
            (Action::PageUp, Focus::Games) => self.selected = self.selected.saturating_sub(5),
            (Action::PageDown, Focus::Games) => self.selected = (self.selected + 5).min(last),
            _ => {}
        }
        None
    }

    fn grid(&mut self, action: Action, last: usize) {
        let columns = LIBRARY_COLUMNS;
        match action {
            Action::Up if self.selected < columns => self.focus = Focus::Settings,
            Action::Up => self.selected -= columns,
            // Moving down into a shorter last row lands on its final card.
            Action::Down if self.selected / columns < last / columns => {
                self.selected = (self.selected + columns).min(last)
            }
            Action::PageUp => self.selected = self.selected.saturating_sub(columns * 3),
            Action::PageDown => self.selected = (self.selected + columns * 3).min(last),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_dock_and_corner() {
        let mut home = Home::default();
        home.handle(Action::Up, 7, false);
        assert_eq!(home.handle(Action::Accept, 7, false), Some(HomeChoice::Settings));
        home.handle(Action::Down, 7, false);
        home.handle(Action::Right, 7, false);
        assert_eq!(home.handle(Action::Accept, 7, false), Some(HomeChoice::Game(1)));
        home.handle(Action::Down, 7, false);
        assert_eq!(home.handle(Action::Accept, 7, false), Some(HomeChoice::Dock(DockButton::Library)));
    }

    #[test]
    fn library_moves_by_rows() {
        let mut home = Home { library: true, ..Home::default() };
        home.handle(Action::Down, 8, false);
        assert_eq!(home.handle(Action::Accept, 8, false), Some(HomeChoice::Game(6)));
    }

    #[test]
    fn empty_library_can_still_reach_buttons() {
        assert_eq!(Home::default().handle(Action::Accept, 0, false), Some(HomeChoice::Dock(DockButton::Library)));
    }
}
