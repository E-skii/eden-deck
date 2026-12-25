//! What is on the dashboard and how the controller moves around it.

use crate::{hotkeys::Hotkey, input::Action, settings::{CONTROLLER_FROM, PERFORMANCE_FROM, SETTINGS}};

/// How many recently played games the panel shows.
pub const RECENT: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tile {
    Resume,
    Home,
    Settings,
    Performance,
    Controller,
    Restart,
    CloseGame,
    Live(Hotkey),
    FrameGen,
    OpenEden,
    Rescan,
    Exit,
    Recent(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Quick,
    Settings,
    Performance,
    Controller,
}

pub const TABS: [Tab; 4] = [Tab::Quick, Tab::Settings, Tab::Performance, Tab::Controller];

/// What the player asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Close,
    Tile(Tile),
    Change { setting: usize, forward: bool },
    ApplyAndRestart,
    FindEden,
    /// Step through the ways of setting up the controller.
    Setup { forward: bool },
    FrameGenSetup,
}

#[derive(Default)]
pub struct Dashboard {
    pub tab: Tab,
    pub selected: usize,
    pub confirming: bool,
}

/// The quick access panel, row by row. `selected` counts through the rows in order.
pub fn rows(playing: bool, recent: usize) -> Vec<Vec<Tile>> {
    use Hotkey::*;
    use Tile::*;
    let mut rows = if playing {
        vec![
            vec![Resume],
            vec![Home, Settings, Performance, Controller, Restart],
            vec![CloseGame, Exit],
            vec![Live(Screenshot), Live(Docked), Live(SpeedLimit)],
            vec![Live(Filter), Live(GpuMode), FrameGen],
            vec![Live(VolumeDown), Live(Mute), Live(VolumeUp)],
        ]
    } else {
        vec![vec![Home], vec![Settings, Performance, Controller, OpenEden], vec![Rescan, Exit]]
    };
    if recent > 0 {
        rows.push((0..recent.min(RECENT)).map(Recent).collect());
    }
    rows
}

/// Which of `SETTINGS` a tab lists.
pub fn shown_settings(tab: Tab) -> std::ops::Range<usize> {
    match tab {
        Tab::Controller => CONTROLLER_FROM..SETTINGS.len(),
        Tab::Performance => PERFORMANCE_FROM..CONTROLLER_FROM,
        _ => 0..PERFORMANCE_FROM,
    }
}

/// Moves a flat index around rows of different lengths, keeping the column where possible.
fn navigate(rows: &[Vec<Tile>], selected: usize, action: Action) -> usize {
    let total: usize = rows.iter().map(Vec::len).sum();
    let (mut row, mut start) = (0, 0);
    while row + 1 < rows.len() && selected >= start + rows[row].len() {
        start += rows[row].len();
        row += 1;
    }
    let column = selected - start;
    match action {
        Action::Left => selected.saturating_sub(1),
        Action::Right => (selected + 1).min(total - 1),
        Action::Up if row > 0 => start - rows[row - 1].len() + column.min(rows[row - 1].len() - 1),
        Action::Down if row + 1 < rows.len() => start + rows[row].len() + column.min(rows[row + 1].len() - 1),
        _ => selected,
    }
}

impl Dashboard {
    pub fn open(&mut self, tab: Tab) {
        *self = Self { tab, ..Self::default() };
    }

    /// `needs_confirm` says which choices would lose unsaved progress.
    pub fn handle(&mut self, action: Action, playing: bool, recent: usize,
                  needs_confirm: impl Fn(Choice) -> bool) -> Option<Choice> {
        if action == Action::Cancel {
            return Some(Choice::Close);
        }
        if matches!(action, Action::PageUp | Action::PageDown) {
            let at = TABS.iter().position(|&t| t == self.tab).unwrap_or(0);
            self.tab = TABS[if action == Action::PageUp { at.saturating_sub(1) } else { (at + 1).min(TABS.len() - 1) }];
            self.selected = 0;
            self.confirming = false;
            return None;
        }
        if action != Action::Accept {
            self.confirming = false;
        }
        match self.tab {
            Tab::Quick => {
                let rows = rows(playing, recent);
                let tiles: Vec<Tile> = rows.concat();
                self.selected = self.selected.min(tiles.len() - 1);
                if action == Action::Accept {
                    return self.confirmed(Choice::Tile(tiles[self.selected]), needs_confirm);
                }
                self.selected = navigate(&rows, self.selected, action);
                None
            }
            Tab::Settings | Tab::Performance | Tab::Controller => {
                let shown = shown_settings(self.tab);
                // Rows after the settings: where Eden is and frame generation setup, or the
                // controller setup.
                let extra = match self.tab {
                    Tab::Settings => 2,
                    Tab::Controller => 1,
                    _ => 0,
                };
                let rows = shown.len() + extra + usize::from(playing);
                let row = self.selected.min(rows - 1);
                match action {
                    Action::Up => self.selected = (row + rows - 1) % rows,
                    Action::Down => self.selected = (row + 1) % rows,
                    Action::Left | Action::Right | Action::Accept if row < shown.len() => {
                        return Some(Choice::Change { setting: shown.start + row, forward: action != Action::Left });
                    }
                    Action::Accept if row == shown.len() && self.tab == Tab::Settings => return Some(Choice::FindEden),
                    Action::Accept if row == shown.len() + 1 && self.tab == Tab::Settings => {
                        return Some(Choice::FrameGenSetup);
                    }
                    Action::Left | Action::Right | Action::Accept if row == shown.len() && self.tab == Tab::Controller => {
                        return Some(Choice::Setup { forward: action != Action::Left });
                    }
                    Action::Accept if row >= shown.len() + extra => return self.confirmed(Choice::ApplyAndRestart, needs_confirm),
                    _ => {}
                }
                None
            }
        }
    }

    fn confirmed(&mut self, choice: Choice, needs_confirm: impl Fn(Choice) -> bool) -> Option<Choice> {
        if needs_confirm(choice) && !self.confirming {
            self.confirming = true;
            return None;
        }
        self.confirming = false;
        Some(choice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_navigation_and_confirmation() {
        let mut d = Dashboard::default();
        let quit = |c| c == Choice::Tile(Tile::CloseGame);
        d.handle(Action::Down, true, 1, quit);
        d.handle(Action::Down, true, 1, quit);
        assert_eq!(d.handle(Action::Accept, true, 1, quit), None);
        assert!(d.confirming);
        assert_eq!(d.handle(Action::Accept, true, 1, quit), Some(Choice::Tile(Tile::CloseGame)));
        for _ in 0..6 {
            d.handle(Action::Down, true, 1, quit);
        }
        assert_eq!(d.handle(Action::Accept, true, 1, quit), Some(Choice::Tile(Tile::Recent(0))));
    }

    #[test]
    fn shoulders_switch_tabs() {
        let mut c = Dashboard::default();
        for _ in 0..3 {
            c.handle(Action::PageDown, false, 0, |_| false);
        }
        assert_eq!(c.tab, Tab::Controller);
        assert_eq!(c.handle(Action::Right, false, 0, |_| false),
            Some(Choice::Change { setting: CONTROLLER_FROM, forward: true }));

        let mut d = Dashboard::default();
        d.handle(Action::PageDown, false, 0, |_| false);
        assert_eq!(d.handle(Action::Right, false, 0, |_| false), Some(Choice::Change { setting: 0, forward: true }));
    }
}
