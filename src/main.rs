//! Eden Deck: pick a game with the controller, press Select + Start for the dashboard.

mod art;
mod config;
mod controls;
mod dashboard;
mod framegen;
mod gfx;
mod gyro;
mod gyro_server;
mod home;
mod hotkeys;
mod input;
mod library;
mod motion_server;
mod mouse;
mod nsp;
mod picker;
mod preferences;
mod process;
mod settings;
mod steam_shortcut;
mod status;
mod ui;
mod ui_sounds;
mod update;

use config::{Config, Game};
use controls::{Pad, Setup};
use dashboard::{Choice, Dashboard, Tab, Tile};
use gfx::{Frame, Icon};
use home::{DockButton, Focus, Home, HomeChoice};
use hotkeys::Hotkey;
use input::{Action, Input};
use picker::{Kind, Picked, Picker};
use preferences::{Preferences, Setting as AppSetting};
use process::Eden;
use sdl2::{
    controller::GameController, event::Event, pixels::PixelFormatEnum, render::Canvas, video::Window, AudioSubsystem, VideoSubsystem,
};
use settings::SETTINGS;
use ui::Hit;
use ui_sounds::Player as UiSounds;
use update::Update;
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, sync::mpsc::Receiver, time::{Duration, Instant}};

/// Time for Eden to get keyboard focus back before a shortcut is sent.
const FOCUS_DELAY: Duration = Duration::from_millis(500);
/// Time for Eden to act on a shortcut before the menu covers it again.
const RETURN_DELAY: Duration = Duration::from_millis(350);

#[derive(Clone, Copy, PartialEq)]
enum Confirm {
    Switch,
    Exit,
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    /// Eden is in front and the launcher has no window.
    Game,
    Dashboard { from_home: bool },
    /// Asks for the Eden AppImage when it cannot be found.
    Setup,
    /// The menu for one game.
    Manage,
    /// The file browser, and the dashboard to return to (`None` means setup).
    Browse { dashboard_from_home: Option<bool> },
}

const MANAGE_BUTTONS: usize = 4;

const SETUP_BUTTONS: [&str; 3] = ["Find Eden", "Check again", "Not now"];

struct App {
    games: Vec<Game>,
    /// Updates, DLC and folders found by the last search.
    found: library::Library,
    /// Cover art arriving from the background download.
    art: Receiver<art::Update>,
    /// A running `build.sh`.
    update: Option<Update>,
    /// The controller last used, and how to set Eden up for it.
    pad: Option<Pad>,
    setup: Setup,
    preferences: Preferences,
    sounds: UiSounds,
    frame_gen: framegen::Status,
    /// A running lsfg-vk download.
    installing: Option<Receiver<Result<(), &'static str>>>,
    recent: Vec<PathBuf>,
    hidden: Vec<PathBuf>,
    /// The game whose menu is open, and the highlighted button.
    managing: Option<(PathBuf, usize)>,
    config: Config,
    eden: Option<Eden>,
    /// The game Eden was started with; `None` when Eden was opened on its own.
    playing: Option<PathBuf>,
    /// What to start once Eden has closed: a game, or `Some(None)` for Eden on its own.
    next: Option<Option<PathBuf>>,
    /// Settings waiting for Eden to exit, because it rewrites its file on the way out.
    pending: BTreeMap<usize, &'static str>,
    ini: String,
    /// The running game's settings: Eden's file at launch, plus the shortcuts sent since.
    live: String,
    dashboard: Dashboard,
    screen: Screen,
    home: Home,
    picker: Option<Picker>,
    setup_button: usize,
    /// A home screen action waiting for a second press.
    confirm: Option<Confirm>,
    hotkey: Option<(Hotkey, Instant)>,
    /// When to bring the menu back after a shortcut.
    reopen: Option<Instant>,
    /// Open while the gyro test is on screen.
    gyro: Option<gyro::Gyro>,
    /// `None` if its port could not be opened.
    gyro_server: Option<gyro_server::Server>,
    server_install: Option<Receiver<Result<(), &'static str>>>,
    message: Option<String>,
}

impl App {
    fn new(audio: Option<AudioSubsystem>) -> Self {
        let (config, message) = match Config::load() {
            Ok(config) => (config, None),
            Err(error) => (Config::default(), Some(error)),
        };
        let (preferences, preference_message) = match Preferences::load() {
            Ok(preferences) => (preferences, None),
            Err(error) => (Preferences::default(), Some(error)),
        };
        let (sounds, audio_message) = UiSounds::new(audio, preferences.audio_device.as_deref());
        let message = message.or(preference_message).or(audio_message);
        // Look in the usual places before asking.
        let screen = if config.find_eden().is_some() { Screen::Home } else { Screen::Setup };
        let mut found = config.scan_games();
        let games = std::mem::take(&mut found.games);
        let mut app = Self {
            art: art::fetch(&games),
            games,
            found,
            update: None,
            pad: None,
            setup: Setup::load(),
            preferences,
            sounds,
            frame_gen: framegen::Status::default(),
            installing: None,
            recent: config::load_recent(),
            hidden: config::load_hidden(),
            managing: None,
            config,
            eden: None,
            playing: None,
            next: None,
            pending: BTreeMap::new(),
            ini: String::new(),
            live: String::new(),
            dashboard: Dashboard::default(),
            screen,
            picker: None,
            setup_button: 0,
            home: Home::default(),
            confirm: None,
            hotkey: None,
            reopen: None,
            gyro: None,
            gyro_server: None,
            server_install: None,
            message,
        };
        app.setup_eden();
        app
    }

    /// Points Eden at what was found. Only while it is closed, as it rewrites its file on exit.
    fn setup_eden(&mut self) {
        let path = self.config.eden_config_path();
        if self.eden.is_some() || !path.is_file() {
            return;
        }
        let done = settings::register_folders(&path, &self.found.game_folders, &self.found.content_folders)
            .and_then(|()| settings::skip_close_question(&path));
        if let Err(error) = done {
            self.message = Some(format!("Could not update Eden's settings: {error}"));
        }
    }

    fn needs_window(&self) -> bool {
        self.eden.is_none() || self.screen != Screen::Game
    }

    /// Games on screen: recently played first, then the rest by name. Hidden games only
    /// appear under All games.
    fn shelf(&self) -> Vec<&Game> {
        let mut shelf = self.played();
        shelf.extend(self.games.iter().filter(|g| !self.recent.contains(&g.path)));
        shelf.retain(|g| self.home.library || !self.hidden.contains(&g.path));
        shelf
    }

    /// Recent games that still exist.
    fn played(&self) -> Vec<&Game> {
        self.recent.iter().filter_map(|p| self.games.iter().find(|g| &g.path == p)).collect()
    }

    fn is_playing(&self, game: &Path) -> bool {
        self.eden.is_some() && self.playing.as_deref() == Some(game)
    }

    fn reload_ini(&mut self) {
        self.frame_gen = framegen::status();
        self.ini = fs::read_to_string(self.config.eden_config_path()).unwrap_or_default();
        // Frame generation is kept apart from Eden's file, but read the same way.
        if !self.ini.is_empty() {
            self.ini.push('\n');
            self.ini.push_str(&framegen::read(&framegen::file()));
        }
    }

    /// Pauses any running game and shows the dashboard.
    fn open_dashboard(&mut self, tab: Tab) {
        if let Some(eden) = &self.eden {
            if eden.closing() {
                return;
            }
            if self.preferences.pause_on_quick_access {
                eden.pause();
            }
        }
        self.reload_ini();
        self.hotkey = None;
        self.reopen = None;
        self.message = None;
        self.confirm = None;
        self.screen = Screen::Dashboard { from_home: self.screen == Screen::Home };
        self.dashboard.open(tab);
    }

    /// Shows the menu again on the same page and button, after a shortcut.
    fn return_to_menu(&mut self) {
        let Some(eden) = &self.eden else { return };
        if self.screen != Screen::Game || eden.closing() {
            return;
        }
        if self.preferences.pause_on_quick_access {
            eden.pause();
        }
        self.screen = Screen::Dashboard { from_home: false };
    }

    /// Back to wherever the dashboard was opened from.
    fn close_dashboard(&mut self) {
        match self.screen {
            Screen::Dashboard { from_home: false } => self.resume(),
            _ => self.go_home(),
        }
    }

    fn resume(&mut self) {
        match &self.eden {
            Some(eden) => {
                eden.resume();
                self.screen = Screen::Game;
            }
            None => self.go_home(),
        }
    }

    /// A running game stays paused while the home screen is up.
    fn go_home(&mut self) {
        if let Some(eden) = &self.eden {
            if !eden.closing() {
                eden.pause();
            }
        }
        self.screen = Screen::Home;
        self.confirm = None;
    }

    fn launch(&mut self, game: Option<PathBuf>) {
        self.save_pending();
        self.setup_eden();
        let Some(program) = self.config.find_eden() else {
            self.screen = Screen::Setup;
            self.setup_button = 0;
            return;
        };
        let ini = self.config.eden_config_path();
        if self.eden.is_none() && ini.is_file() {
            // Another controller's own gyro wins over the Deck's.
            let own_gyro = self.pad.as_ref().is_some_and(|pad| pad.motion && !controls::is_deck(&pad.guid));
            let server = match () {
                _ if own_gyro => None,
                _ if self.preferences.gyro_in_games && self.gyro_server.is_some() && !gyro::deck_devices().is_empty() => {
                    Some(gyro_server::PORT)
                }
                _ if motion_server::installed() => Some(26760),
                _ => None,
            };
            if let Some(gyro_server) = &self.gyro_server {
                gyro_server.set_enabled(self.preferences.gyro_in_games);
                gyro_server.sent.store(0, std::sync::atomic::Ordering::Relaxed);
            }
            if let Err(error) = controls::prepare(&ini, &self.setup, self.pad.as_ref(), server) {
                self.message = Some(format!("Could not set up the controller: {error}"));
            }
        }
        self.live = fs::read_to_string(&ini).unwrap_or_default();
        match Eden::launch(&program, game.as_deref()) {
            Ok(running) => {
                if let Some(game) = &game {
                    config::remember(&mut self.recent, game);
                }
                self.eden = Some(running);
                self.playing = game;
                self.screen = Screen::Game;
                self.home = Home::default();
            }
            Err(error) => self.message = Some(format!("Could not start Eden: {error}")),
        }
    }

    /// Close the running game, then start `next` if there is one.
    fn switch_to(&mut self, next: Option<Option<PathBuf>>) {
        self.screen = if next.is_some() { Screen::Game } else { Screen::Home };
        self.next = next;
        self.confirm = None;
        if let Some(eden) = &mut self.eden {
            eden.close();
        }
    }

    fn save_pending(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let changes: Vec<_> = self.pending.iter().map(|(&i, &v)| (i, v)).collect();
        match settings::save(&self.config.eden_config_path(), &changes) {
            Ok(()) => self.pending.clear(),
            Err(error) => self.message = Some(format!("Could not save Eden settings: {error}")),
        }
    }

    /// Returns false when the launcher should exit.
    fn handle(&mut self, action: Action) -> bool {
        if self.screen != Screen::Game || action == Action::Menu {
            self.sounds.play(action, &self.preferences);
        }
        match (self.screen, action) {
            (Screen::Setup, Action::Menu) => {}
            (Screen::Manage, Action::Menu) => self.go_home(),
            (Screen::Manage, _) => self.handle_manage(action),
            (Screen::Setup, _) => self.handle_setup(action),
            (Screen::Browse { dashboard_from_home }, Action::Menu) => self.close_browser(dashboard_from_home),
            (Screen::Browse { dashboard_from_home }, _) => self.handle_browser(action, dashboard_from_home),
            (Screen::Dashboard { .. }, Action::Menu) => self.close_dashboard(),
            (_, Action::Menu) => self.open_dashboard(Tab::Quick),
            (Screen::Dashboard { .. }, _) => return self.handle_dashboard(action),
            (Screen::Home, _) => return self.handle_home(action),
            (Screen::Game, _) if self.eden.is_none() => self.go_home(),
            (Screen::Game, _) => {} // the controller belongs to the game
        }
        true
    }

    fn handle_setup(&mut self, action: Action) {
        match action {
            Action::Left => self.setup_button = self.setup_button.saturating_sub(1),
            Action::Right => self.setup_button = (self.setup_button + 1).min(SETUP_BUTTONS.len() - 1),
            Action::Cancel => self.go_home(),
            Action::Accept => match self.setup_button {
                0 => self.browse(None),
                1 => match self.config.find_eden() {
                    Some(_) => {
                        self.go_home();
                        self.message = Some("Eden found".into());
                    }
                    None => self.message = Some("Still not there. Try Find Eden.".into()),
                },
                _ => self.go_home(),
            },
            _ => {}
        }
    }

    /// Opens the file browser near the current AppImage, or in the home folder.
    fn browse(&mut self, dashboard_from_home: Option<bool>) {
        let start = self.config.find_eden().and_then(|p| p.parent().map(Path::to_path_buf));
        self.picker = Some(Picker::open(start.unwrap_or_else(config::home)));
        self.screen = Screen::Browse { dashboard_from_home };
        self.message = None;
    }

    fn close_browser(&mut self, dashboard_from_home: Option<bool>) {
        self.picker = None;
        self.screen = match dashboard_from_home {
            Some(from_home) => Screen::Dashboard { from_home },
            None => Screen::Setup,
        };
    }

    fn handle_browser(&mut self, action: Action, dashboard_from_home: Option<bool>) {
        match self.picker.as_mut().and_then(|p| p.handle(action)) {
            Some(Picked::Closed) => self.close_browser(dashboard_from_home),
            Some(Picked::File(path)) => match self.config.choose_eden(&path) {
                Ok(()) => {
                    self.close_browser(dashboard_from_home);
                    if dashboard_from_home.is_none() {
                        self.go_home();
                    }
                    self.message = Some("Eden location saved".into());
                }
                Err(error) => self.message = Some(error),
            },
            None => {}
        }
    }

    /// Returns false when the launcher should exit.
    fn handle_home(&mut self, action: Action) -> bool {
        if self.eden.as_ref().is_some_and(Eden::closing) {
            return true;
        }
        if action == Action::Cancel {
            if self.confirm.is_some() {
                self.confirm = None;
            } else if self.home.library {
                self.home.library = false;
            } else if self.eden.is_some() {
                self.resume();
            }
            return true;
        }
        if action != Action::Accept {
            self.confirm = None;
        }
        let playing = self.eden.is_some();
        let count = self.shelf().len();
        if action == Action::Manage && self.home.focus == Focus::Games {
            let selected = self.home.selected.min(count.saturating_sub(1));
            if let Some(path) = self.shelf().get(selected).map(|g| g.path.clone()) {
                self.managing = Some((path, 0));
                self.screen = Screen::Manage;
                self.message = None;
            }
            return true;
        }
        match self.home.handle(action, count, playing) {
            Some(HomeChoice::Settings) => self.open_dashboard(Tab::Menu),
            Some(HomeChoice::Dock(button)) => match button {
                DockButton::Settings => self.open_dashboard(Tab::Menu),
                DockButton::Library => {
                    self.home.library = true;
                    self.home.focus = Focus::Games;
                }
                DockButton::OpenEden => self.launch(None),
                DockButton::Rescan => self.rescan(),
                DockButton::Update if self.update.is_none() => {
                    self.start_update();
                }
                DockButton::Update => {}
                DockButton::Exit => {
                    if (!playing && self.update.is_none()) || self.confirm == Some(Confirm::Exit) {
                        return false;
                    }
                    self.confirm = Some(Confirm::Exit);
                }
            },
            Some(HomeChoice::Game(position)) => {
                if let Some(path) = self.shelf().get(position).map(|g| g.path.clone()) {
                    self.play(path);
                }
            }
            None => {}
        }
        true
    }

    /// Highlights what the mouse is on. A changed highlight cancels a pending confirmation.
    fn point(&mut self, hit: Hit) {
        match (self.screen, hit) {
            (Screen::Home, Hit::Card(i)) => {
                if self.home.selected != i || self.home.focus != Focus::Games {
                    self.confirm = None;
                }
                self.home.selected = i;
                self.home.focus = Focus::Games;
            }
            (Screen::Home, Hit::Dock(i)) => {
                if self.home.focus != Focus::Dock(i) {
                    self.confirm = None;
                }
                self.home.focus = Focus::Dock(i);
            }
            (Screen::Home, Hit::Gear) => self.home.focus = Focus::Settings,
            (Screen::Dashboard { .. }, Hit::Tile(i) | Hit::Row(i)) => {
                if self.dashboard.selected != i {
                    self.dashboard.confirming = false;
                }
                self.dashboard.selected = i;
            }
            (Screen::Setup, Hit::Button(i)) => self.setup_button = i,
            (Screen::Manage, Hit::Button(i)) => {
                if let Some((_, selected)) = &mut self.managing {
                    *selected = i;
                }
            }
            (Screen::Browse { .. }, Hit::Entry(i)) => {
                if let Some(picker) = &mut self.picker {
                    picker.selected = i;
                }
            }
            _ => {}
        }
    }

    fn start_update(&mut self) {
        match Update::start(&self.config.source_dir(), &update::log_path()) {
            Ok(update) => {
                self.update = Some(update);
                self.message = None;
            }
            Err(error) => self.message = Some(format!("Could not update: {error}")),
        }
    }

    fn add_steam_shortcut(&mut self, path: &Path) {
        let Some(game) = self.games.iter().find(|game| game.path == path) else {
            self.message = Some("Could not find that game in the library.".into());
            return;
        };
        let result = steam_shortcut::launcher()
            .and_then(|launcher| steam_shortcut::add(game, &launcher, self.preferences.shortcut_artwork));
        self.message = Some(match result {
            Ok(steam_shortcut::AddResult::Added) => format!("Added {} to Steam.", game.title),
            Ok(steam_shortcut::AddResult::AlreadyAdded) => format!("{} is already in Steam.", game.title),
            Err(error) => error,
        });
    }

    /// Resumes or starts a game. Replacing a paused one takes a second press.
    fn play(&mut self, path: PathBuf) {
        if self.is_playing(&path) {
            self.resume();
        } else if self.eden.is_none() {
            self.message = None;
            self.launch(Some(path));
        } else if self.confirm == Some(Confirm::Switch) {
            self.switch_to(Some(Some(path)));
        } else {
            self.confirm = Some(Confirm::Switch);
        }
    }

    fn handle_manage(&mut self, action: Action) {
        let Some((path, selected)) = self.managing.clone() else { return self.go_home() };
        match action {
            Action::Left => self.managing = Some((path, selected.saturating_sub(1))),
            Action::Right => self.managing = Some((path, (selected + 1).min(MANAGE_BUTTONS - 1))),
            Action::Cancel => self.go_home(),
            Action::Accept => {
                self.go_home();
                match selected {
                    0 => self.play(path),
                    1 => {
                        if let Err(error) = config::toggle_hidden(&mut self.hidden, &path) {
                            self.message = Some(format!("Could not save that: {error}"));
                        }
                    }
                    2 => self.add_steam_shortcut(&path),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn rescan(&mut self) {
        self.found = self.config.scan_games();
        self.games = std::mem::take(&mut self.found.games);
        self.art = art::fetch(&self.games);
        self.home = Home::default();
        self.go_home();
        let (games, updates, dlc) = (self.games.len(), self.found.updates, self.found.dlc);
        self.message = Some(format!("Found: {games} games, {updates} updates, {dlc} DLC"));
        self.setup_eden();
    }

    fn handle_dashboard(&mut self, action: Action) -> bool {
        let playing = self.eden.is_some();
        let needs_confirm = |choice| {
            playing && matches!(choice, Choice::ApplyAndRestart | Choice::Tile(Tile::CloseGame | Tile::Restart | Tile::Exit))
        };
        let Some(choice) = self.dashboard.handle(action, playing, needs_confirm) else { return true };
        match choice {
            Choice::Close => self.close_dashboard(),
            Choice::Change { setting, forward } => self.change(setting, forward),
            Choice::AppSetting { setting, forward } => self.change_app_setting(setting, forward),
            Choice::AudioOutput { forward } => self.change_audio_output(forward),
            Choice::OpenAudioSetup => self.dashboard.enter(Tab::AudioSetup),
            Choice::OpenEdenSettings => self.dashboard.enter(Tab::EdenSettings),
            Choice::TestAudio => self.message = self.sounds.test().err().or(Some("Test sound played.".into())),
            Choice::RefreshAudio => {
                self.sounds.refresh_devices();
                self.message = Some("Audio output list refreshed.".into());
            }
            Choice::ApplyAndRestart => self.switch_to(Some(self.playing.clone())),
            Choice::Setup { forward } => self.change_setup(forward),
            Choice::ResetGyroTest => {
                if let Some(gyro) = &mut self.gyro {
                    gyro.reset();
                }
            }
            Choice::InstallMotionServer => {
                if motion_server::installed() {
                    self.message = Some("Already installed. Restart the game with Gyro in games Off to use it.".into());
                } else if self.server_install.is_none() {
                    self.server_install = Some(motion_server::install());
                    self.message = Some("Downloading the motion server...".into());
                }
            }
            Choice::OpenGyroTest => self.dashboard.enter(Tab::Gyro),
            Choice::OpenGyroHelp => self.dashboard.enter(Tab::GyroHelp),
            Choice::DeckGyro => {
                self.preferences.gyro_in_games = !self.preferences.gyro_in_games;
                if let Some(server) = &self.gyro_server {
                    server.set_enabled(self.preferences.gyro_in_games);
                }
                match self.preferences.save() {
                    Ok(()) => self.message = Some("Restart the game to apply.".into()),
                    Err(error) => {
                        self.preferences.gyro_in_games = !self.preferences.gyro_in_games;
                        self.message = Some(error);
                    }
                }
            }
            Choice::FrameGenSetup => {
                self.frame_gen = framegen::status();
                if self.frame_gen != framegen::Status::NotInstalled {
                    self.message = Some(self.frame_gen.help().into());
                } else if self.installing.is_none() {
                    self.installing = Some(framegen::install());
                    self.message = Some("Downloading lsfg-vk...".into());
                }
            }
            Choice::FindEden => {
                if let Screen::Dashboard { from_home } = self.screen {
                    self.browse(Some(from_home));
                }
            }
            Choice::Tile(tile) => match tile {
                Tile::Resume => self.resume(),
                Tile::Home => self.go_home(),
                Tile::Page(page) => self.dashboard.enter(page),
                Tile::CloseGame => self.switch_to(None),
                Tile::Restart => self.switch_to(Some(self.playing.clone())),
                Tile::FrameGen => self.cycle_frame_gen(),
                Tile::Live(key) => {
                    self.resume();
                    self.hotkey = Some((key, Instant::now() + FOCUS_DELAY));
                }
                Tile::OpenEden => self.launch(None),
                Tile::Rescan => self.rescan(),
                Tile::Exit => return false,
            },
        }
        true
    }

    fn change_setup(&mut self, forward: bool) {
        let choices = Setup::choices(&self.config.eden_config_path());
        let at = choices.iter().position(|c| *c == self.setup).unwrap_or(0);
        let next = if forward { (at + 1).min(choices.len() - 1) } else { at.saturating_sub(1) };
        self.setup = choices[next].clone();
        if let Err(error) = self.setup.save() {
            self.message = Some(format!("Could not save that: {error}"));
        }
    }

    fn change_app_setting(&mut self, setting: usize, forward: bool) {
        let Some(&setting_key) = preferences::SETTINGS.get(setting) else { return };
        let value = setting_key.step(&self.preferences, forward);
        let previous = self.preferences.clone();
        self.preferences.set(setting_key, value);
        if let Err(error) = self.preferences.save() {
            self.preferences = previous;
            self.message = Some(error);
            return;
        }
        if setting_key == AppSetting::PauseOnQuickAccess && matches!(self.screen, Screen::Dashboard { from_home: false }) {
            if let Some(eden) = &self.eden {
                if self.preferences.pause_on_quick_access {
                    eden.pause();
                } else {
                    eden.resume();
                }
            }
        }
        self.message = match setting_key {
            AppSetting::LaunchLastGame => Some("Saved. Takes effect next time Eden Deck opens.".into()),
            AppSetting::PauseOnQuickAccess => Some("Saved. Quick Access pause behavior updated.".into()),
            AppSetting::ShortcutArtwork => Some("Saved. New Steam shortcuts will use this choice.".into()),
            AppSetting::UiSounds | AppSetting::SoundVolume => None,
        };
    }

    fn change_audio_output(&mut self, forward: bool) {
        let outputs = self.sounds.outputs();
        if outputs.is_empty() {
            self.message = Some("No audio outputs are available.".into());
            return;
        }
        let current = outputs.iter().position(|device| *device == self.preferences.audio_device).unwrap_or(0);
        let next = if forward { (current + 1).min(outputs.len() - 1) } else { current.saturating_sub(1) };
        let device = outputs[next].clone();
        if let Err(error) = self.sounds.set_device(device.as_deref()) {
            self.message = Some(error);
            return;
        }
        let previous = self.preferences.audio_device.clone();
        self.preferences.audio_device = device.clone();
        if let Err(error) = self.preferences.save() {
            self.preferences.audio_device = previous.clone();
            let _ = self.sounds.set_device(previous.as_deref());
            self.message = Some(error);
            return;
        }
        self.message = Some(match device {
            Some(name) => format!("Audio output set to {name}."),
            None => "Audio output set to the system default.".into(),
        });
    }

    fn value(&self, setting: usize) -> &str {
        if SETTINGS[setting].key() == settings::FSR_MODE {
            return settings::fsr_mode(self.value(index_of("resolution_setup")), self.value(index_of("scaling_filter")));
        }
        self.pending.get(&setting).copied().unwrap_or_else(|| SETTINGS[setting].read(&self.ini))
    }

    fn change(&mut self, setting: usize, forward: bool) {
        if self.ini.is_empty() {
            self.message = Some("No Eden settings file yet. Open Eden once, close it, then try again.".into());
            return;
        }
        let value = SETTINGS[setting].step(self.value(setting), forward);
        if framegen::is_frame_gen(&SETTINGS[setting]) && !framegen::installed() {
            self.message = Some("Install it first: Settings > Frame gen setup".into());
            return;
        }
        if framegen::is_frame_gen(&SETTINGS[setting]) {
            if value != self.value(setting) {
                self.set_frame_gen(setting, value);
            }
            return;
        }
        if value == self.value(setting) {
            return;
        }
        if SETTINGS[setting].key() == settings::FSR_MODE {
            let (resolution, filter) = (index_of("resolution_setup"), index_of("scaling_filter"));
            // Only the values on offer can be waiting to be saved.
            let current = SETTINGS[resolution].choices.iter().find(|c| c.0 == self.value(resolution)).map_or("3", |c| c.0);
            let (new_resolution, new_filter) = settings::fsr_values(value, current);
            self.pending.insert(resolution, new_resolution);
            self.pending.insert(filter, new_filter);
        } else {
            self.pending.insert(setting, value);
        }
        if self.eden.is_none() {
            self.save_pending();
            self.reload_ini();
        }
    }

    /// Saved at once, even during a game: lsfg-vk notices the change.
    fn set_frame_gen(&mut self, setting: usize, value: &str) {
        if let Err(error) = framegen::save(&framegen::file(), setting, value) {
            self.message = Some(format!("Could not save that: {error}"));
            return;
        }
        self.reload_ini();
        self.message = match &self.eden {
            _ if self.frame_gen != framegen::Status::Ready => Some(self.frame_gen.help().into()),
            Some(eden) if !eden.frame_gen => Some("Restart the game once to use frame gen.".into()),
            _ => None,
        };
    }

    /// The Quick Access button: Off, 2x, 3x, 4x and round again.
    fn cycle_frame_gen(&mut self) {
        self.frame_gen = framegen::status();
        if self.frame_gen != framegen::Status::Ready {
            self.message = Some(match self.frame_gen {
                framegen::Status::NotInstalled => "Install it first: Settings > Frame gen setup".into(),
                status => status.help().into(),
            });
            return;
        }
        let setting = index_of("multiplier");
        let choices = SETTINGS[setting].choices;
        let at = choices.iter().position(|c| c.0 == self.value(setting)).unwrap_or(0);
        self.set_frame_gen(setting, choices[(at + 1) % choices.len()].0);
    }

    /// Reads the gyro only while its test page is showing.
    fn test_gyro(&mut self) {
        if !matches!(self.screen, Screen::Dashboard { .. }) || self.dashboard.tab != Tab::Gyro {
            self.gyro = None;
            return;
        }
        let instance = self.pad.as_ref().map(|pad| pad.instance);
        if self.gyro.as_ref().is_none_or(|gyro| gyro.instance != instance) {
            self.gyro = Some(gyro::Gyro::open(instance));
        }
        if let Some(gyro) = &mut self.gyro {
            gyro.poll();
        }
    }

    fn tick(&mut self) {
        self.test_gyro();
        if let Some(result) = self.server_install.as_ref().and_then(|r| r.try_recv().ok()) {
            self.server_install = None;
            self.message = Some(match result {
                Ok(()) => {
                    // The server replaces direct access to the Deck's controller.
                    self.preferences.gyro_in_games = false;
                    self.preferences.save().err().unwrap_or_else(|| "Motion server installed. Restart the game.".into())
                }
                Err(error) => error.into(),
            });
        }
        if let Some(result) = self.installing.as_ref().and_then(|r| r.try_recv().ok()) {
            self.installing = None;
            self.frame_gen = framegen::status();
            self.message = Some(match result {
                Ok(()) => self.frame_gen.help().into(),
                Err(error) => error.into(),
            });
        }
        if let Some(result) = self.update.as_mut().and_then(Update::poll) {
            self.update = None;
            self.message = Some(result.into());
        }
        while let Ok(update) = self.art.try_recv() {
            match update {
                Ok((path, art)) => {
                    for game in self.games.iter_mut().filter(|g| g.path == path) {
                        game.art = Some(art.clone());
                    }
                }
                Err(error) => self.message = Some(error),
            }
        }
        if let Some((key, at)) = self.hotkey {
            if Instant::now() >= at {
                self.hotkey = None;
                match key.send() {
                    Ok(()) => self.live = settings::after_shortcut(&self.live, key),
                    Err(error) => {
                        self.message = Some(format!("Could not send the shortcut: {error}"));
                        eprintln!("shortcut failed: {error}");
                    }
                }
                self.reopen = Some(Instant::now() + RETURN_DELAY);
            }
        }
        if self.reopen.is_some_and(|at| Instant::now() >= at) {
            self.reopen = None;
            self.return_to_menu();
        }
        let Some(status) = self.eden.as_mut().and_then(Eden::poll) else { return };
        let asked = self.eden.as_ref().is_some_and(Eden::closing);
        self.eden = None;
        self.playing = None;
        self.hotkey = None;
        self.reopen = None;
        self.go_home();
        // Eden may have cached new game icons while it was running.
        for game in &mut self.games {
            game.art = config::find_art(&game.path, game.id.as_deref());
        }
        self.message = (!status.success() && !asked).then(|| format!("Eden closed unexpectedly ({status})."));
        self.save_pending();
        if let Some(next) = self.next.take() {
            self.launch(next);
        }
    }

    fn cards(&self) -> Vec<ui::Card> {
        let closing = self.eden.as_ref().is_some_and(Eden::closing);
        self.shelf()
            .iter()
            .map(|game| ui::Card {
                title: game.title.clone(),
                note: match () {
                    _ if self.is_playing(&game.path) && !closing => "Paused. Press A to resume",
                    _ if self.hidden.contains(&game.path) => "Hidden from home",
                    _ if self.recent.first() == Some(&game.path) => "Last played",
                    _ => "",
                }
                .into(),
                art: game.art.clone(),
            })
            .collect()
    }

    fn home_view(&self) -> (ui::Screen, Option<String>, Vec<(&'static str, &'static str)>) {
        let cards = self.cards();
        let selected = self.home.selected.min(cards.len().saturating_sub(1));
        let note = match self.confirm {
            Some(Confirm::Switch) => Some("Press A again to close the paused game. Unsaved progress is lost.".into()),
            Some(Confirm::Exit) if self.eden.is_some() => Some("Press A again to exit. Unsaved progress is lost.".into()),
            Some(Confirm::Exit) => Some("Press A again to exit. The update may not finish.".into()),
            None if self.eden.as_ref().is_some_and(Eden::closing) => Some("Closing...".to_string()),
            None => self.update.as_ref().map(|_| "Updating, this takes a few minutes. Keep Eden Deck open.".into()),
        };
        let mut hints = vec![("A", "Select"), ("Y", "Settings")];
        if self.home.library {
            hints.push(("B", "Back"));
        } else if self.eden.is_some() {
            hints.push(("B", "Resume"));
        }
        if self.home.focus == Focus::Games && !cards.is_empty() {
            hints.push(("START", "Manage"));
        }
        hints.push(("SELECT + START", "Quick access"));
        let settings_focused = self.home.focus == Focus::Settings;
        let screen = if self.home.library {
            ui::Screen::Library { cards, selected, settings_focused }
        } else {
            let focus = match self.home.focus {
                Focus::Settings => ui::Focus::Settings,
                Focus::Dock(i) => ui::Focus::Dock(i),
                Focus::Games if cards.is_empty() => ui::Focus::Dock(0),
                Focus::Games => ui::Focus::Card,
            };
            let dock = home::dock(self.eden.is_some())
                .iter()
                .map(|button| match button {
                    DockButton::Library => (Icon::Grid, "All games".into()),
                    DockButton::Settings => (Icon::Gear, "Settings".into()),
                    DockButton::OpenEden => (Icon::Window, "Open Eden".into()),
                    DockButton::Rescan => (Icon::Refresh, "Rescan".into()),
                    DockButton::Update => (Icon::Up, if self.update.is_some() { "Updating..." } else { "Update" }.into()),
                    DockButton::Exit => (Icon::Power, "Exit".into()),
                })
                .collect();
            let all_hidden = cards.is_empty() && !self.games.is_empty();
            ui::Screen::Home { cards, selected, focus, dock, all_hidden }
        };
        (screen, note, hints)
    }

    fn tile(&self, tile: Tile) -> ui::Tile {
        let (label, icon) = match tile {
            Tile::Resume => ("Resume", Icon::Play),
            Tile::Home => ("Home", Icon::Home),
            Tile::CloseGame => ("Quit game", Icon::Close),
            Tile::Restart => ("Restart game", Icon::Restart),
            Tile::Exit => ("Exit app", Icon::Power),
            Tile::OpenEden => ("Open Eden", Icon::Window),
            Tile::Rescan => ("Rescan", Icon::Refresh),
            Tile::Live(Hotkey::Screenshot) => ("Screenshot", Icon::Camera),
            Tile::Live(Hotkey::Docked) => ("Console mode", Icon::Dock),
            Tile::Live(Hotkey::Filter) => ("Filter", Icon::Filter),
            Tile::Live(Hotkey::GpuMode) => ("GPU mode", Icon::Chip),
            Tile::Live(Hotkey::SpeedLimit) => ("Speed limit", Icon::Gauge),
            Tile::Live(Hotkey::Mute) => ("Mute", Icon::Mute),
            Tile::Live(Hotkey::VolumeDown) => ("Volume -", Icon::VolumeDown),
            Tile::Live(Hotkey::VolumeUp) => ("Volume +", Icon::VolumeUp),
            Tile::FrameGen => ("Frame gen", Icon::Play),
            Tile::Page(Tab::Performance) => ("Performance", Icon::Gauge),
            Tile::Page(Tab::Tools) => ("Game tools", Icon::Camera),
            Tile::Page(Tab::Controller) => ("Controller", Icon::Pad),
            Tile::Page(Tab::Gyro) => ("Gyro test and setup", Icon::Pad),
            Tile::Page(Tab::Settings) => ("Eden Deck", Icon::Gear),
            Tile::Page(Tab::AudioSetup) => ("Audio setup", Icon::VolumeUp),
            Tile::Page(Tab::EdenSettings) => ("Eden settings", Icon::Gear),
            Tile::Page(_) => ("Settings", Icon::Gear),
        };
        let detail = match tile {
            Tile::Page(Tab::Performance) => Some("Graphics, FSR and frame generation"),
            Tile::Page(Tab::Tools) => Some("Screenshot, dock mode, filters and restart"),
            Tile::Page(Tab::Controller) => Some("Type, buttons, vibration and motion"),
            Tile::Page(Tab::Settings) => Some("Sounds, launch and app behavior"),
            Tile::Page(Tab::Gyro) => Some("Check the sensor and turn motion on"),
            Tile::Page(Tab::AudioSetup) => Some("Choose and test audio output"),
            Tile::Page(Tab::EdenSettings) => Some("Game volume"),
            Tile::Page(_) => Some("Settings"),
            _ => None,
        };
        let help = match tile {
            Tile::Resume => "Select to return to the running game.",
            Tile::Home => "Return to Eden Deck. The game stays paused on the home screen.",
            Tile::CloseGame => "Close Eden and return to Eden Deck. Unsaved progress may be lost.",
            Tile::Restart => "Close and reopen the current game. Unsaved progress may be lost.",
            Tile::Exit => "Close Eden Deck. A running game is closed first.",
            Tile::OpenEden => "Open Eden without selecting a game.",
            Tile::Rescan => "Search your configured game folders again and refresh the library.",
            Tile::Live(Hotkey::Screenshot) => "Take a screenshot, then return here.",
            Tile::Live(Hotkey::Docked) => "Switch between Docked and Handheld. Applies now.",
            Tile::Live(Hotkey::Filter) => "Cycle to the next graphics filter. Applies now.",
            Tile::Live(Hotkey::GpuMode) => "Switch GPU accuracy. Applies now.",
            Tile::Live(Hotkey::SpeedLimit) => "Turn the speed limiter off or on. Applies now. Set the percentage under Performance.",
            Tile::Live(Hotkey::Mute) => "Mute or unmute the game. Applies now.",
            Tile::Live(Hotkey::VolumeDown) => "Lower the game volume. Applies now.",
            Tile::Live(Hotkey::VolumeUp) => "Raise the game volume. Applies now.",
            Tile::FrameGen => "Cycle frame generation. LSFG setup and Lossless Scaling are required.",
            Tile::Page(Tab::Performance) => "Open video settings, including resolution, FSR and frame generation.",
            Tile::Page(Tab::Tools) => "Open in-game actions such as screenshot, dock mode and graphics filters.",
            Tile::Page(Tab::Controller) => "Open controller type, button layout, vibration and motion settings.",
            Tile::Page(Tab::Settings) => "Open Eden Deck preferences and links to audio and Eden settings.",
            Tile::Page(Tab::Gyro) => "See live gyro readings and set up motion controls.",
            Tile::Page(Tab::AudioSetup) => "Choose the sound output device, test it, and refresh the device list.",
            Tile::Page(Tab::EdenSettings) => "Open settings stored in Eden's emulator configuration.",
            Tile::Page(_) => "Select to open this settings page.",
        };
        let applies = match tile {
            Tile::Live(_) => "No restart needed",
            Tile::FrameGen => "No restart needed, except once on first use",
            Tile::Restart => "Restarts the game",
            Tile::Page(Tab::Performance) => "Needs a game restart, except frame generation",
            Tile::Page(Tab::Controller | Tab::EdenSettings) => "Changes need a game restart",
            Tile::Page(Tab::Tools) => "Only Restart game restarts anything",
            Tile::Page(Tab::Settings) => "Each setting says when it applies",
            Tile::Page(Tab::AudioSetup) => "No restart needed",
            Tile::Page(Tab::Gyro) => "Testing needs no restart",
            _ => "",
        };
        ui::Tile { label: label.into(), icon, detail: detail.map(String::from), help, applies, warning: false, state: self.tile_state(tile) }
    }

    /// What a game tool is set to right now, and whether that counts as on.
    fn tile_state(&self, tile: Tile) -> Option<(String, bool)> {
        let live = |key| settings::by_key(key).read(&self.live);
        let value = match tile {
            Tile::Live(Hotkey::Docked) => if live("use_docked_mode") == "0" { "Handheld" } else { "Docked" },
            Tile::Live(Hotkey::Filter) => settings::filter_name(live("scaling_filter")),
            Tile::Live(Hotkey::GpuMode) => if live("gpu_accuracy") == "0" { "Fast" } else { "Accurate" },
            Tile::Live(Hotkey::SpeedLimit) => {
                return Some(match live("speed_limit") {
                    "unlimited" => ("Off".into(), false),
                    percent => (format!("{percent}%"), true),
                })
            }
            Tile::FrameGen => {
                let multiplier = self.value(index_of("multiplier"));
                return Some(match () {
                    _ if self.frame_gen != framegen::Status::Ready => ("Set up".into(), false),
                    _ if multiplier == "1" => ("Off".into(), false),
                    _ if self.eden.as_ref().is_some_and(|eden| !eden.frame_gen) => ("Restart".into(), false),
                    _ => (format!("{multiplier}x"), true),
                });
            }
            _ => return None,
        };
        Some((value.into(), true))
    }

    fn panel_view(&self) -> (ui::Screen, Option<String>, Vec<(&'static str, &'static str)>) {
        let playing = self.eden.is_some();
        let game = self.playing.as_ref().and_then(|p| self.games.iter().find(|g| &g.path == p));
        let selected = self.dashboard.selected;
        let (panel, note, hints) = match self.dashboard.tab {
            tab @ (Tab::Quick | Tab::Tools | Tab::Menu) => {
                let mut index = 0;
                let rows = dashboard::rows(tab, playing)
                    .into_iter()
                    .map(|row| {
                        row.into_iter()
                            .map(|tile| {
                                let warning = self.dashboard.confirming && index == selected;
                                index += 1;
                                let mut shown = self.tile(tile);
                                if warning {
                                    shown.label = "Confirm?".into();
                                    shown.warning = true;
                                }
                                shown
                            })
                            .collect()
                    })
                    .collect();
                let note = self.dashboard.confirming.then(|| "Press A again. Unsaved progress is lost.".to_string());
                let panel = ui::Panel::Tiles { title: tab.title(), back: !matches!(tab, Tab::Quick | Tab::Menu), rows, selected };
                (panel, note, vec![("A", "Select"), ("B", "Back")])
            }
            Tab::Settings => {
                let mut rows: Vec<ui::Row> = preferences::SETTINGS
                    .iter()
                    .map(|setting| ui::Row {
                        label: setting.label().into(),
                        applies: match setting {
                            AppSetting::LaunchLastGame => "Next time the app opens",
                            AppSetting::ShortcutArtwork => "New shortcuts only",
                            _ => "Applies now",
                        },
                        value: setting.shown(&self.preferences),
                        help: setting.help(),
                        position: setting.position(&self.preferences),
                        changed: false,
                    })
                    .collect();
                let eden = self.config.find_eden();
                let name = eden.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
                rows.push(ui::Row {
                    label: "Eden AppImage".into(), applies: "Next game launch",
                    value: name.unwrap_or_else(|| "Not found".into()),
                    help: "Select this row to browse for Eden's AppImage. Eden must be installed separately.",
                    position: None,
                    changed: false,
                });
                let value = if self.installing.is_some() { "Installing..." } else { self.frame_gen.label() };
                rows.push(ui::Row {
                    label: "Frame gen setup".into(), applies: "",
                    value: value.into(),
                    help: "Select to install or check LSFG. Follow the instructions to enable frame generation in Eden.",
                    position: None,
                    changed: false,
                });
                rows.push(ui::Row {
                    label: "Audio setup".into(), applies: "",
                    value: "Output and test sound".into(),
                    help: "Select to choose an output device, play a test tone, or refresh the device list.",
                    position: None,
                    changed: false,
                });
                let panel = ui::Panel::List {
                    title: Tab::Settings.title(),
                    rows,
                    apply: Some("Eden emulator settings".into()),
                    apply_help: Some("Select to open Eden's own settings. Changes there are saved separately from Eden Deck preferences."),
                    selected,
                    warning: false,
                };
                (panel, None, vec![("B", "Back"), ("< >", "Saved automatically")])
            }
            Tab::Gyro => {
                let status = self.gyro.as_ref().map_or(gyro::Status::NoData, gyro::Gyro::status);
                let rate = self.gyro.as_ref().map_or([0.0; 3], |gyro| gyro.rate);
                let row = |label: &str, value: String, help, applies, position| ui::Row {
                    label: label.into(),
                    applies,
                    value,
                    help,
                    position,
                    changed: false,
                };
                let axis = |label, value: f32, help| row(label, format!("{:+.0} deg/s", value.round()), help, "", None);
                let on = self.preferences.gyro_in_games;
                let motion = index_of("motion_enabled");
                let value = self.value(motion);
                let known = !self.ini.is_empty();
                let rows = vec![
                    row("Sensor", status.label().into(), status.help(), "", None),
                    axis("Tilt forward / back", rate[0], "Tip the top of the controller towards and away from you."),
                    axis("Turn left / right", rate[1], "Turn the controller like a steering wheel lying flat."),
                    axis("Lean left / right", rate[2], "Raise one side of the controller, then the other."),
                    row(
                        "Gyro in games",
                        if on { "On" } else { "Off" }.into(),
                        "Eden Deck sends the Deck's gyro to Eden. Turn off to use another motion server.",
                        "Needs game restart",
                        Some((usize::from(on), 2)),
                    ),
                    row(
                        "Motion controls",
                        if known { SETTINGS[motion].shown(value) } else { "-".into() },
                        "Eden's motion switch. Keep On, with Button setup on Automatic.",
                        "Needs game restart",
                        if known { SETTINGS[motion].position(value) } else { None },
                    ),
                    row(
                        "Motion server",
                        match () {
                            _ if self.server_install.is_some() => "Installing...",
                            _ if motion_server::installed() => "Installed",
                            _ => "Install",
                        }
                        .into(),
                        "Optional fallback: installs SteamDeckGyroDSU from GitHub. Not needed with Gyro in games.",
                        "Needs game restart",
                        None,
                    ),
                    row(
                        "Eden takes motion from",
                        controls::motion_source(&self.ini).into(),
                        "Read from Eden's settings. It is updated when a game starts with Button setup on Automatic.",
                        "",
                        None,
                    ),
                    row(
                        "Sent to Eden",
                        match &self.gyro_server {
                            Some(server) if server.sent.load(std::sync::atomic::Ordering::Relaxed) > 0 => "Yes",
                            Some(_) => "Not yet",
                            None => "Unavailable",
                        }
                        .into(),
                        "Says Yes once Eden asked for the gyro and was sent readings in the last game.",
                        "",
                        None,
                    ),
                    row(
                        "How to set up",
                        "6 steps".into(),
                        "Select for Steam layout, switches, and a fallback if games still ignore the gyro.",
                        "",
                        None,
                    ),
                ];
                let panel = ui::Panel::List {
                    title: Tab::Gyro.title(),
                    rows,
                    apply: None,
                    apply_help: None,
                    selected,
                    warning: false,
                };
                (panel, None, vec![("B", "Back"), ("< >", "Change switches")])
            }
            Tab::GyroHelp => {
                let steps: [(&str, &str, &str); dashboard::GYRO_STEPS] = [
                    ("1. Steam layout", "Gamepad", "Use a Gamepad layout. If Sensor says it is working, leave the gyro setting as it is."),
                    ("2. Test the sensor", "Says Working", "Go back and move the Deck. Sensor should say Working."),
                    ("3. Turn on", "Gyro in games", "Also keep Motion controls On. No server or Eden setup is needed."),
                    ("4. Start the game", "Restart it", "A game already running must be quit and started again."),
                    ("5. In the game", "Motion option", "Many games only use motion after you turn it on in their own options."),
                    ("6. Check", "Sent to Eden", "Quit the game and look at Sent to Eden. Yes means Eden received the gyro."),
                ];
                let rows = steps
                    .into_iter()
                    .map(|(label, value, help)| ui::Row {
                        label: label.into(),
                        applies: "",
                        value: value.into(),
                        help,
                        position: None,
                        changed: false,
                    })
                    .collect();
                let panel = ui::Panel::List {
                    title: Tab::GyroHelp.title(),
                    rows,
                    apply: None,
                    apply_help: None,
                    selected,
                    warning: false,
                };
                (panel, None, vec![("B", "Back")])
            }
            Tab::AudioSetup => {
                let outputs = self.sounds.outputs();
                let selected_output = outputs.iter().position(|device| *device == self.preferences.audio_device);
                let output_label = selected_output
                    .map(|i| outputs[i].as_deref().unwrap_or("System default").to_string())
                    .or_else(|| self.preferences.audio_device.as_ref().map(|device| format!("Unavailable: {device}")))
                    .unwrap_or_else(|| "System default".into());
                let position = selected_output.map(|i| (i, outputs.len()));
                let rows = vec![
                    ui::Row {
                        label: "Audio output".into(), applies: "Applies now",
                        value: output_label,
                        help: "Choose the device for Eden Deck's interface sounds. Use left/right or the arrows to switch.",
                        position,
                        changed: false,
                    },
                    ui::Row {
                        label: "Test sound".into(), applies: "",
                        value: "Play test tone".into(),
                        help: "Select to play a short test tone through the chosen output, even if UI sounds are off.",
                        position: None,
                        changed: false,
                    },
                    ui::Row {
                        label: "Refresh devices".into(), applies: "",
                        value: format!("{} outputs", outputs.len().saturating_sub(1)),
                        help: "Select after connecting or disconnecting an audio device to reload the list.",
                        position: None,
                        changed: false,
                    },
                ];
                let panel = ui::Panel::List {
                    title: Tab::AudioSetup.title(),
                    rows,
                    apply: None,
                    apply_help: None,
                    selected,
                    warning: false,
                };
                (panel, None, vec![("A", "Select"), ("B", "Back"), ("< >", "Choose output")])
            }
            tab @ (Tab::EdenSettings | Tab::Performance | Tab::Controller) => {
                let mut rows: Vec<ui::Row> = dashboard::shown_settings(tab)
                    .map(|i| {
                        let s = &SETTINGS[i];
                        let known = !self.ini.is_empty();
                        ui::Row {
                            label: s.label.into(),
                            applies: if framegen::is_frame_gen(s) { "Applies now (restart on first use)" } else { "Needs game restart" },
                            value: if known { s.shown(self.value(i)) } else { "-".into() },
                            help: s.help(),
                            position: if known { s.position(self.value(i)) } else { None },
                            changed: if s.key() == settings::FSR_MODE {
                                ["resolution_setup", "scaling_filter"].iter().any(|k| self.pending.contains_key(&index_of(k)))
                            } else {
                                self.pending.contains_key(&i)
                            },
                        }
                    })
                    .collect();
                if tab == Tab::Controller {
                    let choices = Setup::choices(&self.config.eden_config_path());
                    rows.push(ui::Row {
                        label: "Button setup".into(),
                        applies: "Needs game restart",
                        value: self.setup.label().into(),
                        help: "Choose automatic controller setup, leave Eden's current mapping unchanged, or load a saved profile.",
                        position: choices.iter().position(|c| *c == self.setup).map(|i| (i, choices.len())),
                        changed: false,
                    });
                    let on = self.preferences.gyro_in_games;
                    rows.push(ui::Row {
                        label: "Gyro in games".into(),
                        applies: "Needs game restart",
                        value: if on { "On" } else { "Off" }.into(),
                        help: "Eden Deck sends the Deck's gyro to Eden. Turn off to use another motion server.",
                        position: Some((usize::from(on), 2)),
                        changed: false,
                    });
                    rows.push(ui::Row {
                        label: "Gyro setup and test".into(),
                        applies: "",
                        value: "Open".into(),
                        help: "Live gyro readings, what Eden is set to use, and step-by-step setup.",
                        position: None,
                        changed: false,
                    });
                }
                let apply = playing.then(|| {
                    let label = if self.dashboard.confirming { "Press A again to restart" } else { "Apply and restart game" };
                    label.to_string()
                });
                let note = self.dashboard.confirming.then(|| "Unsaved progress is lost.".to_string());
                let hint = if playing { "Applies at next launch" } else { "Saved automatically" };
                let panel = ui::Panel::List {
                    title: tab.title(),
                    rows,
                    apply,
                    apply_help: playing.then_some("Apply changed Eden settings by restarting the game. Unsaved progress may be lost."),
                    selected,
                    warning: self.dashboard.confirming,
                };
                (panel, note, vec![("B", "Back"), ("< >", hint)])
            }
        };
        let game_running = playing
            && matches!(self.screen, Screen::Dashboard { from_home: false })
            && !self.preferences.pause_on_quick_access;
        let (heading, subtitle) = match (playing, game) {
            (true, Some(game)) => (game.title.clone(), if game_running { "Game running" } else { "Game paused" }),
            (true, None) => ("Eden".into(), "Paused"),
            _ => ("Eden Deck".into(), "Nothing is running"),
        };
        let art = game.and_then(|g| g.art.clone());
        let subtitle = match (self.dashboard.tab, &self.pad) {
            (Tab::Controller, Some(pad)) => format!("Detected: {}", pad.name),
            (Tab::Controller, None) => "No controller detected. Use a Gamepad layout in Steam.".into(),
            _ => subtitle.to_string(),
        };
        (ui::Screen::Panel { heading, subtitle, art, panel }, note, hints)
    }

    fn setup_view(&self) -> (ui::Screen, Option<String>, Vec<(&'static str, &'static str)>) {
        let screen = ui::Screen::Dialog {
            title: "Where is Eden?".into(),
            lines: vec![
                "Eden Deck needs the Eden emulator, which you install separately.".into(),
                "Put its AppImage in your Applications folder, or choose where it is.".into(),
            ],
            buttons: SETUP_BUTTONS.map(String::from).to_vec(),
            selected: self.setup_button,
        };
        (screen, None, vec![("A", "Select"), ("B", "Not now")])
    }

    fn manage_view(&self) -> (ui::Screen, Option<String>, Vec<(&'static str, &'static str)>) {
        let Some((path, selected)) = &self.managing else { return self.home_view() };
        let title = self.games.iter().find(|g| &g.path == path).map_or_else(String::new, |g| g.title.clone());
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (toggle, help) = if self.hidden.contains(path) {
            ("Show on home", "Hidden from the home screen.")
        } else {
            ("Hide from home", "Hidden games stay in All games. Nothing is deleted.")
        };
        let play = if self.is_playing(path) { "Resume" } else { "Play" };
        let screen = ui::Screen::Dialog {
            title,
            lines: vec![file, help.into(), "Add to Steam to launch this game directly.".into()],
            buttons: [play, toggle, "Add to Steam", "Cancel"].map(String::from).to_vec(),
            selected: *selected,
        };
        (screen, None, vec![("A", "Select"), ("B", "Back")])
    }

    fn browser_view(&self) -> (ui::Screen, Option<String>, Vec<(&'static str, &'static str)>) {
        let Some(picker) = &self.picker else { return self.setup_view() };
        let entries = picker
            .entries
            .iter()
            .map(|e| {
                let icon = match e.kind {
                    Kind::Parent => Icon::Up,
                    Kind::Folder => Icon::Folder,
                    Kind::AppImage => Icon::Play,
                };
                (icon, e.name.clone())
            })
            .collect();
        let screen = ui::Screen::Browser {
            folder: picker.dir.display().to_string(),
            entries,
            selected: picker.selected,
        };
        let note = picker.unreadable.then(|| "This folder cannot be opened.".to_string());
        (screen, note, vec![("A", "Open / choose"), ("B", "Back")])
    }

    fn view(&self) -> ui::View {
        let (screen, note, hints) = match self.screen {
            Screen::Setup => self.setup_view(),
            Screen::Manage => self.manage_view(),
            Screen::Browse { .. } => self.browser_view(),
            Screen::Dashboard { .. } => self.panel_view(),
            _ => self.home_view(),
        };
        ui::View {
            clock: status::clock(),
            battery: status::battery(),
            message: self.message.clone().or(note),
            screen,
            hints,
        }
    }
}

fn open_window(video: &VideoSubsystem) -> Result<Canvas<Window>, String> {
    let mut window = video
        .window("Eden Deck", 1280, 800)
        .fullscreen_desktop()
        .build()
        .map_err(|e| e.to_string())?;
    window.raise();
    window.into_canvas().build().map_err(|e| e.to_string())
}

fn present(canvas: &mut Canvas<Window>, frame: &Frame) -> Result<(), String> {
    let textures = canvas.texture_creator();
    let mut texture = textures
        .create_texture_streaming(PixelFormatEnum::ARGB8888, frame.width as u32, frame.height as u32)
        .map_err(|e| e.to_string())?;
    // SAFETY: viewing `u32` pixels as bytes; same allocation, four times the length.
    let bytes = unsafe { std::slice::from_raw_parts(frame.pixels.as_ptr().cast::<u8>(), frame.pixels.len() * 4) };
    texture.update(None, bytes, frame.width * 4).map_err(|e| e.to_string())?;
    canvas.copy(&texture, None, None)?;
    canvas.present();
    Ok(())
}

/// The controller last pressed, or else the first one.
fn active_pad(pads: &[GameController], active: Option<u32>) -> Option<Pad> {
    let chosen = pads.iter().position(|p| Some(p.instance_id()) == active).unwrap_or(0);
    let pad = controls::describe(pads.get(chosen)?, 0)?;
    // Eden numbers identical controllers in the order they appear.
    let port = pads[..chosen].iter().filter_map(|p| controls::describe(p, 0)).filter(|p| p.guid == pad.guid).count();
    Some(Pad { port, ..pad })
}

fn index_of(key: &str) -> usize {
    SETTINGS.iter().position(|s| s.key() == key).expect("a setting in the table")
}

fn main() -> Result<(), String> {
    let launch_game = steam_shortcut::launch_game_arg()?;
    // Without this SDL ignores the controller while Eden has focus.
    sdl2::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");
    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let audio = sdl.audio().ok();
    let controllers = sdl.game_controller()?;
    let mut events = sdl.event_pump()?;
    let mut painter = ui::Painter::new();
    let mut pads: Vec<GameController> = Vec::new();
    let mut active = None;
    let mut input = Input::default();
    let mut app = App::new(audio);
    match gyro_server::Server::start() {
        Ok(server) => {
            server.set_enabled(app.preferences.gyro_in_games);
            app.gyro_server = Some(server);
        }
        Err(error) => app.message = Some(error),
    }
    let mut launch_game = launch_game.or_else(|| {
        app.preferences
            .launch_last_game
            .then(|| app.recent.iter().find(|path| path.is_file()).cloned())
            .flatten()
    });
    let mut canvas: Option<Canvas<Window>> = None;
    let mut drawn: Option<ui::View> = None;
    let mut animating = false;
    let mut last_draw = Instant::now();

    'running: loop {
        app.tick();
        match (app.needs_window(), canvas.is_some()) {
            (true, false) => {
                canvas = Some(open_window(&video)?);
                drawn = None;
                painter.reset();
            }
            (false, true) => canvas = None,
            _ => {}
        }
        if let Some(canvas) = &mut canvas {
            let view = app.view();
            if animating || drawn.as_ref() != Some(&view) {
                let dt = if animating { last_draw.elapsed().as_secs_f32().min(0.05) } else { 0.016 };
                last_draw = Instant::now();
                let (width, height) = canvas.output_size()?;
                let mut frame = Frame::new(width as usize, height as usize);
                animating = painter.draw(&mut frame, &view, dt);
                present(canvas, &frame)?;
                drawn = Some(view);
            }
        } else {
            animating = false;
        }

        let first = events.wait_event_timeout(if animating { 4 } else { 100 });
        let rest: Vec<Event> = events.poll_iter().collect();
        for event in first.into_iter().chain(rest) {
            match event {
                Event::Quit { .. } => break 'running,
                Event::Window { .. } => drawn = None,
                Event::ControllerDeviceAdded { which, .. } => match controllers.open(which) {
                    Ok(pad) => {
                        pads.push(pad);
                        app.pad = active_pad(&pads, active);
                    }
                    Err(error) => eprintln!("could not open controller: {error}"),
                },
                Event::ControllerDeviceRemoved { which, .. } => {
                    pads.retain(|pad| pad.instance_id() != which);
                    app.pad = active_pad(&pads, active);
                }
                // The controller you are pressing buttons on is the one Eden should use.
                Event::ControllerButtonDown { which, .. } if active != Some(which) => {
                    active = Some(which);
                    app.pad = active_pad(&pads, active);
                }
                _ => {}
            }
            if let Some(action) = input.translate(&event).or_else(|| app.mouse(&event, &painter)) {
                let had_window = app.needs_window();
                if !app.handle(action) {
                    break 'running;
                }
                if had_window != app.needs_window() {
                    input.clear_pending();
                }
            }
        }
        // Only after the first events, so the controller is known and Eden can be set up for it.
        if let Some(game) = launch_game.take() {
            if game.is_file() {
                app.launch(Some(game));
            } else {
                app.message = Some(format!("The Steam shortcut's game file is missing: {}", game.display()));
            }
        }
    }

    if let Some(eden) = app.eden.take() {
        eden.shutdown();
    }
    app.save_pending();
    Ok(())
}
