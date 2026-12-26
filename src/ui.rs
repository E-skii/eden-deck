//! The console look. `View` is plain data describing a screen; `Painter` draws it,
//! easing focus and scrolling towards where the view says they should be.

use crate::{
    gfx::{Color, Fonts, Frame, Icon, Picture, Rect, Weight},
    home::LIBRARY_COLUMNS,
};
use std::{collections::HashMap, path::PathBuf};

const TEXT: Color = Color::rgb(244, 245, 250);
const MUTED: Color = Color::rgb(160, 165, 185);
const ACCENT: Color = Color::rgb(124, 104, 255);
const ACCENT_2: Color = Color::rgb(46, 211, 214);
const DANGER: Color = Color::rgb(224, 68, 92);
const PANEL: Color = Color::rgb(17, 19, 29);
const CARD: Color = Color(255, 255, 255, 18);
const EDGE: Color = Color(255, 255, 255, 26);
const PLACEHOLDERS: [(Color, Color); 6] = [
    (Color::rgb(122, 92, 255), Color::rgb(45, 30, 110)),
    (Color::rgb(30, 170, 190), Color::rgb(12, 58, 86)),
    (Color::rgb(230, 80, 130), Color::rgb(92, 24, 70)),
    (Color::rgb(60, 185, 120), Color::rgb(14, 72, 62)),
    (Color::rgb(245, 150, 60), Color::rgb(110, 44, 30)),
    (Color::rgb(80, 130, 245), Color::rgb(24, 40, 110)),
];

#[derive(PartialEq, Clone)]
pub struct Card {
    pub title: String,
    pub note: String,
    pub art: Option<PathBuf>,
}

#[derive(PartialEq, Clone)]
pub enum Focus {
    Card,
    Dock(usize),
    Settings,
}

#[derive(PartialEq, Clone)]
pub struct Tile {
    pub label: String,
    pub icon: Icon,
    /// Set for a full-width line that leads to another page, saying what is there.
    pub detail: Option<String>,
    /// Explanation for the selected tile, shown in the panel's left area.
    pub help: &'static str,
    /// Whether it needs a restart, shown under the explanation. Empty if it changes nothing.
    pub applies: &'static str,
    pub warning: bool,
    /// The setting's current value, and whether to show it as lit rather than off.
    pub state: Option<(String, bool)>,
}

#[derive(PartialEq, Clone)]
pub struct Row {
    pub label: String,
    /// When a change takes effect, shown under the label.
    pub applies: &'static str,
    pub value: String,
    /// Explanation for the selected setting, shown in the panel's left area.
    pub help: &'static str,
    /// Position among the choices: (index, count).
    pub position: Option<(usize, usize)>,
    pub changed: bool,
}

#[derive(PartialEq, Clone)]
pub enum Panel {
    /// Buttons and links: the main page and game tools. `back` is set on pages under the main one.
    Tiles { title: &'static str, back: bool, rows: Vec<Vec<Tile>>, selected: usize },
    /// A page of settings, scrolling if there are many.
    List {
        title: &'static str,
        rows: Vec<Row>,
        apply: Option<String>,
        apply_help: Option<&'static str>,
        selected: usize,
        warning: bool,
    },
}

#[derive(PartialEq, Clone)]
pub enum Screen {
    Home { cards: Vec<Card>, selected: usize, focus: Focus, dock: Vec<(Icon, String)>, all_hidden: bool },
    Library { cards: Vec<Card>, selected: usize, settings_focused: bool },
    /// The slide-in quick access and settings panel, over the current game's artwork.
    Panel { heading: String, subtitle: String, art: Option<PathBuf>, panel: Panel },
    Dialog { title: String, lines: Vec<String>, buttons: Vec<String>, selected: usize },
    Browser { folder: String, entries: Vec<(Icon, String)>, selected: usize },
}

#[derive(PartialEq, Clone)]
pub struct View {
    pub clock: String,
    pub battery: Option<u8>,
    pub message: Option<String>,
    pub screen: Screen,
    /// (button, what it does)
    pub hints: Vec<(&'static str, &'static str)>,
}

/// Something on screen that the mouse can point at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Card(usize),
    Dock(usize),
    Gear,
    /// The page title, which leads back.
    Back,
    Tile(usize),
    Row(usize),
    /// The left or right arrow of the highlighted setting.
    Arrow { forward: bool },
    Button(usize),
    Entry(usize),
}

#[derive(Default)]
struct Motion {
    scroll: f32,
    /// Focus ring rectangle as it glides between items.
    ring: Option<[f32; 4]>,
    panel: f32,
    /// First row in view of a long settings page, and which page that is.
    first: (usize, &'static str),
    moving: bool,
}

impl Motion {
    fn ease(&mut self, value: f32, target: f32, dt: f32) -> f32 {
        let next = target + (value - target) * (-dt * 18.0).exp();
        if (next - target).abs() < 0.4 {
            target
        } else {
            self.moving = true;
            next
        }
    }

    fn ring(&mut self, target: Rect, dt: f32) -> Rect {
        let goal = [target.x, target.y, target.w, target.h];
        let mut now = self.ring.unwrap_or(goal);
        for (value, goal) in now.iter_mut().zip(goal) {
            *value = self.ease(*value, goal, dt);
        }
        self.ring = Some(now);
        Rect::new(now[0], now[1], now[2], now[3])
    }
}

#[derive(Default)]
struct Art {
    pictures: HashMap<PathBuf, Option<Picture>>,
    /// Full-screen backdrop, reused until the artwork behind it changes.
    backdrop: Option<(Option<PathBuf>, String, usize, Vec<u32>)>,
}

impl Art {
    fn get(&mut self, path: Option<&PathBuf>) -> Option<&Picture> {
        let path = path?;
        self.pictures.entry(path.clone()).or_insert_with(|| Picture::load(path)).as_ref()
    }

    /// A dark wash coloured by the artwork (or the placeholder colour for `title`).
    fn backdrop(&mut self, f: &mut Frame, path: Option<&PathBuf>, title: &str) {
        if let Some((p, t, width, pixels)) = &self.backdrop {
            if p.as_ref() == path && t == title && *width == f.width && pixels.len() == f.pixels.len() {
                f.pixels.copy_from_slice(pixels);
                return;
            }
        }
        let all = f.everything();
        f.fill(all, 0.0, Color::rgb(10, 11, 18));
        let wash = match self.get(path) {
            Some(picture) => picture.blurred(),
            None => Picture::solid(placeholder(title).0),
        };
        f.picture(&wash, all, 0.0, 0.55);
        f.gradient(all, 0.0, Color(8, 9, 15, 70), Color(8, 9, 15, 245));
        self.backdrop = Some((path.cloned(), title.to_string(), f.width, f.pixels.clone()));
    }

    /// Game artwork, or a coloured tile with the initial.
    fn cover(&mut self, f: &mut Frame, fonts: &mut Fonts, card: (&str, Option<&PathBuf>), r: Rect, radius: f32) {
        let (title, path) = card;
        if let Some(picture) = self.get(path) {
            f.picture(picture, r, radius, 1.0);
        } else {
            let (top, bottom) = placeholder(title);
            f.gradient(r, radius, top, bottom);
            let initial: String = title.chars().take(1).flat_map(char::to_uppercase).collect();
            let size = r.h * 0.46;
            let width = Frame::measure(fonts, &initial, size, Weight::Bold);
            f.text(fonts, &initial, r.x + (r.w - width) / 2.0, r.y + r.h * 0.27, size, Weight::Bold, TEXT.alpha(0.92), r.w);
        }
        f.ring(r, radius, 1.5, EDGE);
    }
}

fn placeholder(title: &str) -> (Color, Color) {
    PLACEHOLDERS[title.bytes().map(usize::from).sum::<usize>() % PLACEHOLDERS.len()]
}

fn focus_ring(f: &mut Frame, r: Rect, radius: f32) {
    f.glow(r.grow(4.0), radius + 4.0, 22.0, ACCENT.alpha(0.75));
    f.ring(r.grow(6.0), radius + 6.0, 3.5, ACCENT_2.mix(TEXT, 0.35));
}

fn draw_tooltip(frame: &mut Frame, fonts: &mut Fonts, text: &str, applies: &str) {
    let card = Rect::new(56.0, 590.0, 520.0, 96.0);
    frame.fill(card, 18.0, PANEL.alpha(0.9));
    frame.ring(card, 18.0, 1.0, EDGE);
    frame.text(fonts, "SETTING HELP", 76.0, 601.0, 12.0, Weight::Bold, ACCENT_2, 476.0);
    for (line, text) in wrap_tooltip(fonts, text, 15.0, 476.0).iter().take(3).enumerate() {
        frame.text(fonts, text, 76.0, 623.0 + line as f32 * 18.0, 15.0, Weight::Regular, TEXT, 476.0);
    }
    // Beside the heading, so the messages shown below the card never cover it.
    if !applies.is_empty() {
        frame.text(fonts, applies, 180.0, 601.0, 12.0, Weight::Bold, TEXT, 372.0);
    }
}

fn wrap_tooltip(fonts: &mut Fonts, text: &str, size: f32, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
        if !current.is_empty() && Frame::measure(fonts, &candidate, size, Weight::Regular) > width {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.len() > 3 {
        lines.truncate(3);
        let last = lines.last_mut().expect("three tooltip lines");
        while !last.is_empty() && Frame::measure(fonts, &format!("{last}…"), size, Weight::Regular) > width {
            last.pop();
        }
        last.push('…');
    }
    lines
}

#[allow(clippy::too_many_arguments)]
fn centered(f: &mut Frame, fonts: &mut Fonts, text: &str, r: Rect, y: f32, size: f32, weight: Weight, color: Color) {
    let width = Frame::measure(fonts, text, size, weight).min(r.w);
    f.text(fonts, text, r.x + (r.w - width) / 2.0, y, size, weight, color, r.w);
}

pub struct Painter {
    fonts: Fonts,
    art: Art,
    motion: Motion,
    /// Which kind of screen was drawn last, to restart animations on change.
    /// What was drawn where, later entries on top.
    hits: Vec<(Rect, Hit)>,
    /// Scale and offset of the last frame, to map the mouse back to Deck pixels.
    transform: (f32, f32, f32),
    last: u8,
}

impl Painter {
    pub fn new() -> Self {
        Self { fonts: Fonts::new(), art: Art::default(), motion: Motion::default(), last: 0, hits: Vec::new(), transform: (1.0, 0.0, 0.0) }
    }

    /// Restarts animations, e.g. when the window reopens.
    pub fn reset(&mut self) {
        self.last = 0;
    }

    /// What is under this window position.
    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        let (scale, left, top) = self.transform;
        let (x, y) = (x as f32 / scale - left, y as f32 / scale - top);
        let inside = |r: &Rect| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;
        self.hits.iter().rev().find(|(r, _)| inside(r)).map(|&(_, hit)| hit)
    }

    /// Draws the view and returns true while something is still moving.
    pub fn draw(&mut self, f: &mut Frame, view: &View, dt: f32) -> bool {
        let kind = match &view.screen {
            Screen::Home { .. } => 1,
            Screen::Library { .. } => 2,
            Screen::Panel { .. } => 3,
            Screen::Dialog { .. } => 4,
            Screen::Browser { .. } => 5,
        };
        if kind != self.last {
            self.motion = Motion::default();
            self.last = kind;
        }
        self.motion.moving = false;
        self.hits.clear();
        self.transform = f.transform();
        match &view.screen {
            Screen::Home { cards, selected, focus, dock, all_hidden } => {
                self.home(f, cards, *selected, focus, dock, *all_hidden, dt)
            }
            Screen::Library { cards, selected, settings_focused } => {
                self.library(f, cards, *selected, *settings_focused, dt)
            }
            Screen::Panel { heading, subtitle, art, panel } => self.panel(f, heading, subtitle, art.as_ref(), panel, dt),
            Screen::Dialog { title, lines, buttons, selected } => self.dialog(f, title, lines, buttons, *selected, dt),
            Screen::Browser { folder, entries, selected } => self.browser(f, folder, entries, *selected, dt),
        }
        let in_panel = kind == 3;
        self.status(f, view, matches!(&view.screen, Screen::Home { focus: Focus::Settings, .. }
            | Screen::Library { settings_focused: true, .. }), in_panel, kind < 3);
        self.footer(f, view, in_panel);
        self.motion.moving
    }

    fn status(&mut self, f: &mut Frame, view: &View, settings_focused: bool, in_panel: bool, gear: bool) {
        let fonts = &mut self.fonts;
        let mut right = 1224.0;
        let percent = view.battery.map(|level| format!("{}%", level.min(100)));
        let percent_width = percent.as_ref().map_or(0.0, |text| Frame::measure(fonts, text, 18.0, Weight::Medium));
        if gear {
            let button = Rect::new(right - 52.0, 30.0, 52.0, 52.0);
            self.hits.push((button, Hit::Gear));
            f.fill(button, 26.0, if settings_focused { ACCENT } else { CARD });
            f.ring(button, 26.0, 1.5, EDGE);
            if settings_focused {
                focus_ring(f, button, 26.0);
                let width = Frame::measure(fonts, "Settings", 15.0, Weight::Medium);
                f.text(fonts, "Settings", button.x + 26.0 - width / 2.0, 92.0, 15.0, Weight::Medium, TEXT, 120.0);
            }
            f.icon(Icon::Gear, button.center(), 26.0, TEXT);
            right = button.x - 24.0;
        } else if in_panel {
            // The panel covers the right side, so the clock moves left.
            let width = Frame::measure(fonts, &view.clock, 22.0, Weight::Medium);
            right = 56.0 + width + if percent.is_some() { 62.0 + percent_width } else { 0.0 };
        }
        let width = Frame::measure(fonts, &view.clock, 22.0, Weight::Medium);
        f.text(fonts, &view.clock, right - width, 45.0, 22.0, Weight::Medium, TEXT, width + 2.0);
        if let Some((level, percent)) = view.battery.zip(percent) {
            let label = right - width - 16.0 - percent_width;
            f.text(fonts, &percent, label, 47.0, 18.0, Weight::Medium, TEXT, percent_width + 2.0);
            let x = label - 46.0;
            f.ring(Rect::new(x, 47.0, 34.0, 18.0), 5.0, 2.0, TEXT.alpha(0.8));
            f.fill(Rect::new(x + 35.0, 52.0, 3.0, 8.0), 1.5, TEXT.alpha(0.8));
            let color = if level <= 20 { DANGER } else { ACCENT_2 };
            f.fill(Rect::new(x + 4.0, 51.0, 26.0 * f32::from(level.min(100)) / 100.0, 10.0), 2.0, color);
        }
    }

    /// Controller button prompts along the bottom.
    fn footer(&mut self, f: &mut Frame, view: &View, in_panel: bool) {
        let fonts = &mut self.fonts;
        let mut x = if in_panel { 56.0 } else { 1224.0 };
        let widths: Vec<(f32, f32)> = view
            .hints
            .iter()
            .map(|(button, action)| {
                let badge = (Frame::measure(fonts, button, 14.0, Weight::Bold) + 16.0).max(28.0);
                (badge, Frame::measure(fonts, action, 16.0, Weight::Medium))
            })
            .collect();
        if !in_panel {
            x -= widths.iter().map(|(b, a)| b + a + 34.0).sum::<f32>() - 26.0;
        }
        for ((button, action), (badge, width)) in view.hints.iter().zip(widths) {
            f.fill(Rect::new(x, 752.0, badge, 28.0), 14.0, TEXT.alpha(0.9));
            centered(f, fonts, button, Rect::new(x, 752.0, badge, 28.0), 758.0, 14.0, Weight::Bold, PANEL);
            f.text(fonts, action, x + badge + 8.0, 757.0, 16.0, Weight::Medium, MUTED, width + 4.0);
            x += badge + width + 34.0;
        }
        if let Some(message) = &view.message {
            let limit = if in_panel { 540.0 } else { 900.0 };
            let width = Frame::measure(fonts, message, 17.0, Weight::Medium).min(limit);
            let pill = Rect::new(if in_panel { 56.0 } else { 640.0 - (width + 48.0) / 2.0 }, 690.0, width + 48.0, 44.0);
            f.glow(pill, 22.0, 18.0, Color(0, 0, 0, 150));
            f.fill(pill, 22.0, Color(38, 40, 58, 245));
            f.ring(pill, 22.0, 1.5, ACCENT.alpha(0.8));
            f.text(fonts, message, pill.x + 24.0, 702.0, 17.0, Weight::Medium, TEXT, limit);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn home(&mut self, f: &mut Frame, cards: &[Card], selected: usize, focus: &Focus, dock: &[(Icon, String)], all_hidden: bool, dt: f32) {
        let current = cards.get(selected);
        self.art.backdrop(f, current.and_then(|c| c.art.as_ref()), current.map_or("", |c| &c.title));
        let fonts = &mut self.fonts;

        // Brand mark
        f.gradient(Rect::new(56.0, 38.0, 36.0, 36.0), 11.0, ACCENT, ACCENT_2);
        f.icon(Icon::Play, (75.0, 56.0), 17.0, TEXT);
        f.text(fonts, "Eden Deck", 104.0, 44.0, 22.0, Weight::Bold, TEXT, 200.0);

        if let Some(card) = current {
            f.text(fonts, &card.title, 72.0, 142.0, 46.0, Weight::Bold, TEXT, 1100.0);
            let note = if card.note.is_empty() { "Ready to play" } else { &card.note };
            f.circle((79.0, 211.0), 5.0, ACCENT_2);
            f.text(fonts, note, 94.0, 202.0, 18.0, Weight::Medium, MUTED, 700.0);
        } else {
            let (title, help) = if all_hidden {
                ("All games are hidden", "Open All games and press Start on one to show it.")
            } else {
                ("No games yet", "Add games to ~/Emulation/roms/switch, then choose Rescan.")
            };
            f.text(fonts, title, 72.0, 250.0, 46.0, Weight::Bold, TEXT, 1100.0);
            f.text(fonts, help, 72.0, 320.0, 20.0, Weight::Regular, MUTED, 1100.0);
        }

        // The selected tile is large; the row slides so it stays near the left.
        const SMALL: f32 = 220.0;
        const LARGE: f32 = 304.0;
        const GAP: f32 = 22.0;
        let scroll = self.motion.ease(self.motion.scroll, selected as f32 * (SMALL + GAP), dt);
        self.motion.scroll = scroll;
        let mut focused_rect = None;
        for (i, card) in cards.iter().enumerate() {
            // How "selected" this card currently looks, from 0 to 1.
            let near = (1.0 - (scroll / (SMALL + GAP) - i as f32).abs()).clamp(0.0, 1.0);
            let before = (i as f32 - scroll / (SMALL + GAP)).clamp(0.0, 1.0);
            let x = 72.0 + i as f32 * (SMALL + GAP) - scroll + before * (LARGE - SMALL);
            let side = SMALL + (LARGE - SMALL) * near;
            if x > 1300.0 || x + side < -20.0 {
                continue;
            }
            let r = Rect::new(x, 252.0, side, side);
            self.hits.push((r, Hit::Card(i)));
            f.glow(r, 20.0, 26.0, Color(0, 0, 0, 130));
            self.art.cover(f, fonts, (&card.title, card.art.as_ref()), r, 20.0);
            if i < selected {
                f.fill(r, 20.0, Color(5, 6, 10, 110));
            }
            if i == selected {
                focused_rect = Some(r);
            }
        }
        if let (Some(r), Focus::Card) = (focused_rect, focus) {
            focus_ring(f, r, 20.0);
        }

        // Dock
        let spacing = 128.0;
        let width = spacing * dock.len() as f32;
        let tray = Rect::new(640.0 - width / 2.0 - 14.0, 588.0, width + 28.0, 88.0);
        f.fill(tray, 44.0, CARD);
        f.ring(tray, 44.0, 1.5, EDGE);
        for (i, (icon, label)) in dock.iter().enumerate() {
            let c = (640.0 - width / 2.0 + spacing * (i as f32 + 0.5), 632.0);
            let focused = *focus == Focus::Dock(i);
            let circle = Rect::new(c.0 - 30.0, c.1 - 30.0, 60.0, 60.0);
            self.hits.push((circle.grow(12.0), Hit::Dock(i)));
            if focused {
                focus_ring(f, circle, 30.0);
                f.gradient(circle, 30.0, ACCENT, Color::rgb(88, 70, 210));
                centered(f, fonts, label, Rect::new(c.0 - 100.0, 0.0, 200.0, 0.0), 690.0, 16.0, Weight::Medium, TEXT);
            } else {
                f.fill(circle, 30.0, CARD);
            }
            f.icon(*icon, c, 27.0, TEXT);
        }
    }

    fn library(&mut self, f: &mut Frame, cards: &[Card], selected: usize, settings_focused: bool, dt: f32) {
        let current = cards.get(selected);
        self.art.backdrop(f, current.and_then(|c| c.art.as_ref()), current.map_or("", |c| &c.title));
        let fonts = &mut self.fonts;
        let gap = 24.0;
        let side = (1168.0 - gap * (LIBRARY_COLUMNS as f32 - 1.0)) / LIBRARY_COLUMNS as f32;
        let row_height = side + 58.0;
        let first = (selected / LIBRARY_COLUMNS).saturating_sub(1);
        let scroll = self.motion.ease(self.motion.scroll, first as f32 * row_height, dt);
        self.motion.scroll = scroll;
        let mut focused = None;
        for (i, card) in cards.iter().enumerate() {
            let x = 56.0 + (i % LIBRARY_COLUMNS) as f32 * (side + gap);
            let y = 128.0 + (i / LIBRARY_COLUMNS) as f32 * row_height - scroll;
            // Rows scrolled under the header or footer are not drawn.
            if !(80.0..=730.0 - side).contains(&y) {
                continue;
            }
            let r = Rect::new(x, y, side, side);
            self.hits.push((r, Hit::Card(i)));
            self.art.cover(f, fonts, (&card.title, card.art.as_ref()), r, 16.0);
            let color = if i == selected { TEXT } else { MUTED };
            centered(f, fonts, &card.title, Rect::new(x, y, side, 0.0), y + side + 14.0, 16.0, Weight::Medium, color);
            if i == selected {
                focused = Some(r);
            }
        }
        if let (Some(target), false) = (focused, settings_focused) {
            let r = self.motion.ring(target, dt);
            focus_ring(f, r, 16.0);
        }
        f.text(fonts, "All games", 56.0, 40.0, 32.0, Weight::Bold, TEXT, 400.0);
        let count = format!("{}", cards.len());
        let x = 72.0 + Frame::measure(fonts, "All games", 32.0, Weight::Bold);
        f.text(fonts, &count, x, 49.0, 22.0, Weight::Medium, MUTED, 80.0);
    }

    fn panel(&mut self, f: &mut Frame, heading: &str, subtitle: &str, art: Option<&PathBuf>, panel: &Panel, dt: f32) {
        self.art.backdrop(f, art, heading);
        let slide = self.motion.ease(self.motion.panel, 640.0, dt);
        self.motion.panel = slide;
        let offset = 640.0 - slide;
        let fonts = &mut self.fonts;

        // Left side: what is running.
        let cover = Rect::new(56.0, 180.0, 300.0, 300.0);
        f.glow(cover, 24.0, 40.0, Color(0, 0, 0, 170));
        self.art.cover(f, fonts, (heading, art), cover, 24.0);
        f.text(fonts, heading, 56.0, 508.0, 36.0, Weight::Bold, TEXT, 530.0);
        f.text(fonts, subtitle, 56.0, 558.0, 18.0, Weight::Medium, MUTED, 530.0);
        let help = match panel {
            Panel::Tiles { rows, selected, .. } => rows.iter().flatten().nth(*selected).map(|tile| (tile.help, tile.applies)),
            Panel::List { rows, apply_help, selected, .. } => rows.get(*selected).map(|row| (row.help, row.applies)).or(apply_help.map(|help| (help, ""))),
        };
        if let Some((help, applies)) = help {
            draw_tooltip(f, fonts, help, applies);
        }

        let sheet = Rect::new(640.0 + offset, -30.0, 690.0, 860.0);
        f.glow(sheet, 30.0, 50.0, Color(0, 0, 0, 160));
        f.fill(sheet, 30.0, PANEL.alpha(0.96));
        f.ring(sheet, 30.0, 1.5, EDGE);
        let left = 672.0 + offset;
        let width = 576.0;

        let (title, back) = match panel {
            Panel::Tiles { title, back, .. } => (*title, *back),
            Panel::List { title, .. } => (*title, true),
        };
        let mut x = left;
        if back {
            f.line((x + 12.0, 46.0), (x + 3.0, 55.0), 3.0, MUTED);
            f.line((x + 3.0, 55.0), (x + 12.0, 64.0), 3.0, MUTED);
            x += 30.0;
            self.hits.push((Rect::new(left - 8.0, 30.0, 300.0, 52.0), Hit::Back));
        }
        f.text(fonts, title, x, 38.0, 30.0, Weight::Bold, TEXT, 500.0);

        match panel {
            Panel::Tiles { rows, selected, .. } => {
                let mut y = 104.0;
                let mut index = 0;
                let mut focused = None;
                for row in rows {
                    let link = row[0].detail.is_some();
                    let height = match () {
                        _ if link => 62.0,
                        _ if row.len() == 1 => 68.0,
                        _ if row.iter().any(|tile| tile.state.is_some()) => 114.0,
                        _ => 84.0,
                    };
                    let w = (width - 12.0 * (row.len() as f32 - 1.0)) / row.len() as f32;
                    for (column, tile) in row.iter().enumerate() {
                        let r = Rect::new(left + column as f32 * (w + 12.0), y, w, height);
                        let active = index == *selected;
                        self.hits.push((r, Hit::Tile(index)));
                        if tile.warning {
                            f.fill(r, 18.0, DANGER);
                        } else if active {
                            f.gradient(r, 18.0, ACCENT, Color::rgb(88, 70, 210));
                        } else {
                            f.fill(r, 18.0, CARD);
                        }
                        if let Some(detail) = &tile.detail {
                            f.icon(tile.icon, (r.x + 34.0, r.y + height / 2.0), 25.0, TEXT);
                            f.text(fonts, &tile.label, r.x + 66.0, r.y + 12.0, 19.0, Weight::Medium, TEXT, r.w - 110.0);
                            let soft = if active { TEXT.alpha(0.8) } else { MUTED };
                            f.text(fonts, detail, r.x + 66.0, r.y + 37.0, 14.0, Weight::Regular, soft, r.w - 110.0);
                            let (cx, cy) = (r.x + r.w - 28.0, r.y + height / 2.0);
                            f.line((cx - 4.0, cy - 7.0), (cx + 3.0, cy), 2.5, soft);
                            f.line((cx + 3.0, cy), (cx - 4.0, cy + 7.0), 2.5, soft);
                        } else if row.len() == 1 {
                            let label = Frame::measure(fonts, &tile.label, 21.0, Weight::Medium);
                            let start = r.x + (r.w - label - 36.0) / 2.0;
                            f.icon(tile.icon, (start + 10.0, r.y + height / 2.0), 24.0, TEXT);
                            f.text(fonts, &tile.label, start + 36.0, r.y + 23.0, 21.0, Weight::Medium, TEXT, r.w);
                        } else {
                            f.icon(tile.icon, (r.x + w / 2.0, r.y + 32.0), 27.0, TEXT);
                            centered(f, fonts, &tile.label, r.grow(-6.0), r.y + 56.0, 15.0, Weight::Medium, TEXT);
                            if let Some((value, lit)) = &tile.state {
                                let pill = Rect::new(r.x + 10.0, r.y + 80.0, r.w - 20.0, 26.0);
                                f.fill(pill, 13.0, if *lit { ACCENT_2 } else { PANEL });
                                let color = if *lit { PANEL } else { MUTED };
                                centered(f, fonts, value, pill.grow(-4.0), pill.y + 5.0, 15.0, Weight::Bold, color);
                            }
                        }
                        if active {
                            focused = Some(r);
                        }
                        index += 1;
                    }
                    y += height + if link { 8.0 } else { 14.0 };
                }
                if let Some(target) = focused {
                    // Ring positions are relative to the sheet so sliding in does not lag.
                    let r = self.motion.ring(Rect { x: target.x - offset, ..target }, dt);
                    focus_ring(f, Rect { x: r.x + offset, ..r }, 18.0);
                }
            }
            Panel::List { title, rows, apply, selected, warning, .. } => {
                const VISIBLE: usize = 8;
                // Scroll only when the highlight leaves the view, so a pointer does not drag it.
                if self.motion.first.1 != *title {
                    self.motion.first = (0, title);
                    self.motion.ring = None;
                }
                let at = (*selected).min(rows.len().saturating_sub(1));
                let first = self.motion.first.0.clamp(at.saturating_sub(VISIBLE - 1), at);
                self.motion.first.0 = first;
                let narrow = if rows.len() > VISIBLE { width - 14.0 } else { width };
                let mut focused = None;
                for (line, (i, row)) in rows.iter().enumerate().skip(first).take(VISIBLE).enumerate() {
                    let r = Rect::new(left, 100.0 + line as f32 * 68.0, narrow, 60.0);
                    let active = i == *selected;
                    self.hits.push((r, Hit::Row(i)));
                    f.fill(r, 18.0, if active { ACCENT.alpha(0.32) } else { CARD });
                    if row.changed {
                        f.circle((r.x + 14.0, r.y + 30.0), 4.0, ACCENT_2);
                    }
                    let label_y = if row.applies.is_empty() { r.y + 20.0 } else { r.y + 10.0 };
                    f.text(fonts, &row.label, r.x + 28.0, label_y, 19.0, Weight::Medium, TEXT, 270.0);
                    if !row.applies.is_empty() {
                        let color = if active { TEXT } else { MUTED };
                        f.text(fonts, row.applies, r.x + 28.0, r.y + 36.0, 13.0, Weight::Regular, color, 270.0);
                    }
                    let value_width = Frame::measure(fonts, &row.value, 18.0, Weight::Bold).min(230.0);
                    let right = r.x + r.w - 40.0;
                    let color = if active { TEXT } else { ACCENT_2.mix(TEXT, 0.4) };
                    f.text(fonts, &row.value, right - value_width, r.y + 20.0, 18.0, Weight::Bold, color, value_width + 2.0);
                    if active {
                        let cy = r.y + 30.0;
                        for (x, way) in [(right - value_width - 20.0, -1.0), (right + 18.0, 1.0)] {
                            // A row without choices only opens something, so it points right.
                            if row.position.is_none() && way < 0.0 {
                                continue;
                            }
                            if row.position.is_some() {
                                self.hits.push((Rect::new(x - 16.0, r.y, 32.0, r.h), Hit::Arrow { forward: way > 0.0 }));
                            }
                            f.line((x - 4.0 * way, cy - 7.0), (x + 3.0 * way, cy), 2.5, TEXT);
                            f.line((x + 3.0 * way, cy), (x - 4.0 * way, cy + 7.0), 2.5, TEXT);
                        }
                        focused = Some(r);
                    }
                }
                if rows.len() > VISIBLE {
                    let track = Rect::new(left + width - 5.0, 100.0, 5.0, 68.0 * VISIBLE as f32 - 8.0);
                    f.fill(track, 2.5, CARD);
                    let part = track.h / rows.len() as f32;
                    f.fill(Rect::new(track.x, track.y + part * first as f32, track.w, part * VISIBLE as f32), 2.5, MUTED);
                }
                if let Some(label) = apply {
                    let r = Rect::new(left, 672.0, width, 56.0);
                    let active = *selected == rows.len();
                    self.hits.push((r, Hit::Row(rows.len())));
                    if active && *warning {
                        f.fill(r, 28.0, DANGER);
                    } else if active {
                        f.gradient(r, 28.0, ACCENT, Color::rgb(88, 70, 210));
                    } else {
                        f.fill(r, 28.0, CARD);
                    }
                    centered(f, fonts, label, r, r.y + 19.0, 18.0, Weight::Medium, TEXT);
                    if active {
                        focused = Some(r);
                    }
                }
                if let Some(target) = focused {
                    let r = self.motion.ring(Rect { x: target.x - offset, ..target }, dt);
                    focus_ring(f, Rect { x: r.x + offset, ..r }, 18.0);
                }
            }
        }
    }

    fn dialog(&mut self, f: &mut Frame, title: &str, lines: &[String], buttons: &[String], selected: usize, dt: f32) {
        self.art.backdrop(f, None, "Eden Deck");
        let fonts = &mut self.fonts;
        let card = Rect::new(240.0, 150.0, 800.0, 470.0);
        f.glow(card, 32.0, 60.0, Color(0, 0, 0, 170));
        f.fill(card, 32.0, PANEL.alpha(0.97));
        f.ring(card, 32.0, 1.5, EDGE);
        let badge = Rect::new(604.0, 190.0, 72.0, 72.0);
        f.gradient(badge, 36.0, ACCENT, ACCENT_2);
        f.icon(Icon::Folder, badge.center(), 36.0, TEXT);
        centered(f, fonts, title, card, 290.0, 34.0, Weight::Bold, TEXT);
        for (i, line) in lines.iter().enumerate() {
            centered(f, fonts, line, card.grow(-30.0), 354.0 + i as f32 * 32.0, 19.0, Weight::Regular, MUTED);
        }
        let width = (720.0 - 16.0 * (buttons.len() as f32 - 1.0)) / buttons.len() as f32;
        let mut focused = None;
        for (i, label) in buttons.iter().enumerate() {
            let r = Rect::new(280.0 + i as f32 * (width + 16.0), 508.0, width, 64.0);
            self.hits.push((r, Hit::Button(i)));
            if i == selected {
                f.gradient(r, 32.0, ACCENT, Color::rgb(88, 70, 210));
                focused = Some(r);
            } else {
                f.fill(r, 32.0, CARD);
                f.ring(r, 32.0, 1.0, EDGE);
            }
            centered(f, fonts, label, r, r.y + 22.0, 19.0, Weight::Medium, TEXT);
        }
        if let Some(target) = focused {
            let r = self.motion.ring(target, dt);
            focus_ring(f, r, 32.0);
        }
    }

    fn browser(&mut self, f: &mut Frame, folder: &str, entries: &[(Icon, String)], selected: usize, dt: f32) {
        self.art.backdrop(f, None, "Eden Deck");
        let fonts = &mut self.fonts;
        f.text(fonts, "Find your Eden AppImage", 56.0, 40.0, 32.0, Weight::Bold, TEXT, 700.0);
        f.text(fonts, folder, 56.0, 92.0, 18.0, Weight::Medium, MUTED, 1168.0);
        const VISIBLE: usize = 9;
        let first = (selected + 1).saturating_sub(VISIBLE);
        let mut focused = None;
        for (line, (i, (icon, name))) in entries.iter().enumerate().skip(first).take(VISIBLE).enumerate() {
            let r = Rect::new(56.0, 128.0 + line as f32 * 62.0, 1168.0, 54.0);
            self.hits.push((r, Hit::Entry(i)));
            if i == selected {
                f.fill(r, 16.0, ACCENT.alpha(0.4));
                focused = Some(r);
            } else {
                f.fill(r, 16.0, CARD);
            }
            f.icon(*icon, (r.x + 34.0, r.y + 27.0), 24.0, if *icon == Icon::Play { ACCENT_2 } else { TEXT });
            f.text(fonts, name, r.x + 66.0, r.y + 17.0, 19.0, Weight::Medium, TEXT, r.w - 90.0);
        }
        if let Some(target) = focused {
            let r = self.motion.ring(target, dt);
            focus_ring(f, r, 16.0);
        }
    }
}
