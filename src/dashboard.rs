//! What is on the dashboard and how the controller moves around it.

use crate::{hotkeys::Hotkey, input::Action, settings::{CONTROLLER_FROM, PERFORMANCE_FROM, SETTINGS}};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tile {
    Resume,
    Home,
    /// Opens another page.
    Page(Tab),
    Restart,
    CloseGame,
    Live(Hotkey),
    FrameGen,
    OpenEden,
    Rescan,
    Exit,
}

/// The pages of the panel: the main one, and those it leads to.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Quick,
    Tools,
    Settings,
    Performance,
    Controller,
}

impl Tab {
    pub fn title(self) -> &'static str {
        match self {
            Tab::Quick => "Quick access",
            Tab::Tools => "Game tools",
            Tab::Settings => "Settings",
            Tab::Performance => "Performance",
            Tab::Controller => "Controller",
        }
    }
}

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
    /// The page the panel was opened on; going back from it closes the panel.
    root: Tab,
    pub selected: usize,
    pub confirming: bool,
}

/// The tiles of the main and game tools pages, row by row. `selected` counts through them.
pub fn rows(tab: Tab, playing: bool) -> Vec<Vec<Tile>> {
    use Hotkey::*;
    use Tile::*;
    if tab == Tab::Tools {
        return vec![
            vec![Live(Screenshot), Live(Docked), Live(SpeedLimit)],
            vec![Live(Filter), Live(GpuMode), FrameGen],
            vec![Restart],
        ];
    }
    let mut rows = if playing {
        vec![vec![Resume], vec![Home, CloseGame], vec![Live(VolumeDown), Live(Mute), Live(VolumeUp)]]
    } else {
        vec![vec![Home], vec![OpenEden, Rescan]]
    };
    rows.push(vec![Page(Tab::Performance)]);
    if playing {
        rows.push(vec![Page(Tab::Tools)]);
    }
    rows.extend([vec![Page(Tab::Controller)], vec![Page(Tab::Settings)], vec![Exit]]);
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
        *self = Self { tab, root: tab, ..Self::default() };
    }

    /// Moves to a page from the main one.
    pub fn enter(&mut self, tab: Tab) {
        self.tab = tab;
        self.selected = 0;
        self.confirming = false;
    }

    /// Returns to the main page with the way back in highlighted. False if there is nowhere
    /// to go back to.
    fn back(&mut self, playing: bool) -> bool {
        if self.tab == self.root {
            return false;
        }
        let from = Tile::Page(self.tab);
        let at = rows(Tab::Quick, playing).concat().iter().position(|&t| t == from);
        self.enter(Tab::Quick);
        self.selected = at.unwrap_or(0);
        true
    }

    /// `needs_confirm` says which choices would lose unsaved progress.
    pub fn handle(&mut self, action: Action, playing: bool, needs_confirm: impl Fn(Choice) -> bool) -> Option<Choice> {
        if action == Action::Cancel {
            return (!self.back(playing)).then_some(Choice::Close);
        }
        if action != Action::Accept {
            self.confirming = false;
        }
        match self.tab {
            Tab::Quick | Tab::Tools => {
                let rows = rows(self.tab, playing);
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

    fn press(d: &mut Dashboard, action: Action) -> Option<Choice> {
        d.handle(action, true, |c| c == Choice::Tile(Tile::CloseGame))
    }

    #[test]
    fn grid_navigation_and_confirmation() {
        let mut d = Dashboard::default();
        press(&mut d, Action::Down);
        press(&mut d, Action::Right);
        assert_eq!(press(&mut d, Action::Accept), None);
        assert!(d.confirming);
        assert_eq!(press(&mut d, Action::Accept), Some(Choice::Tile(Tile::CloseGame)));
    }

    #[test]
    fn pages_lead_back_to_the_main_one() {
        let mut d = Dashboard::default();
        for _ in 0..3 {
            press(&mut d, Action::Down);
        }
        assert_eq!(press(&mut d, Action::Accept), Some(Choice::Tile(Tile::Page(Tab::Performance))));
        d.enter(Tab::Performance);
        assert_eq!(press(&mut d, Action::Right), Some(Choice::Change { setting: PERFORMANCE_FROM, forward: true }));
        assert_eq!(press(&mut d, Action::Cancel), None);
        assert_eq!((d.tab, rows(Tab::Quick, true).concat()[d.selected]), (Tab::Quick, Tile::Page(Tab::Performance)));
        assert_eq!(press(&mut d, Action::Cancel), Some(Choice::Close));
        d.open(Tab::Settings);
        assert_eq!(press(&mut d, Action::Cancel), Some(Choice::Close), "opened directly, so B closes");
    }
}
