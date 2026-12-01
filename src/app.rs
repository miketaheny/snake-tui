//! Screens, input handling and drawing.

use crate::game::{Dir, Game, Status, Tile, BONUS_TTL};
use crate::settings::{
    edges_name, format_date, now_secs, ScoreEntry, Store, MAX_H, MAX_W, MIN_H, MIN_W,
};
use crate::ui::{truncate, Buffer, Style, DASHED, HEAVY, ROUND};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::style::Color;
use std::time::{Duration, Instant};

/// After dying, keys are ignored this long so a held key can't restart.
const END_DELAY: Duration = Duration::from_millis(900);
const NOTICE_TIME: Duration = Duration::from_secs(3);
const IDLE_POLL: Duration = Duration::from_millis(200);

const ACCENT: Color = Color::Rgb { r: 110, g: 200, b: 80 };
const MUTED: Color = Color::Rgb { r: 130, g: 130, b: 140 };
const GOLD: Color = Color::Rgb { r: 245, g: 195, b: 40 };
const RED: Color = Color::Rgb { r: 215, g: 55, b: 55 };
const WALL: Color = Color::Rgb { r: 205, g: 205, b: 215 };
const HEAD: Color = Color::Rgb { r: 165, g: 240, b: 105 };
const EYES: Color = Color::Rgb { r: 20, g: 20, b: 20 };
const WHITE: Color = Color::Rgb { r: 255, g: 255, b: 255 };

const MOVE_KEYS: &str = "←↑↓→ / WASD / HJKL";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Menu,
    Game,
    Settings,
    Scores,
    Help,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuItem {
    Resume,
    Play,
    Settings,
    Scores,
    Help,
    Quit,
}

impl MenuItem {
    fn label(self, in_progress: bool) -> &'static str {
        match self {
            MenuItem::Resume => "Resume",
            MenuItem::Play if in_progress => "New game",
            MenuItem::Play => "Play",
            MenuItem::Settings => "Settings",
            MenuItem::Scores => "High scores",
            MenuItem::Help => "Controls",
            MenuItem::Quit => "Quit",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Size,
    Width,
    Height,
    Edges,
    Speed,
    SpeedUp,
    Bonus,
    Reset,
    Back,
}

struct Outcome {
    rank: Option<usize>,
    new_best: bool,
    prev_best: Option<u32>,
}

pub struct App {
    store: Store,
    screen: Screen,
    /// Where Esc returns to from Settings, High scores and Controls.
    back: Screen,
    menu_idx: usize,
    settings_idx: usize,
    confirm_reset: bool,
    game: Option<Game>,
    paused: bool,
    next_tick: Instant,
    ended_at: Option<Instant>,
    outcome: Option<Outcome>,
    term: (u16, u16),
    notice: Option<(String, Instant)>,
    pub quit: bool,
}

impl App {
    pub fn new(store: Store, term: (u16, u16)) -> Self {
        Self {
            store,
            screen: Screen::Menu,
            back: Screen::Menu,
            menu_idx: 0,
            settings_idx: 0,
            confirm_reset: false,
            game: None,
            paused: false,
            next_tick: Instant::now(),
            ended_at: None,
            outcome: None,
            term,
            notice: None,
            quit: false,
        }
    }

    // ----------------------------------------------------------------- timing

    fn running(&self) -> bool {
        self.screen == Screen::Game
            && !self.paused
            && !self.too_small()
            && self.game.as_ref().is_some_and(|g| g.status() == Status::Running)
    }

    /// How long the main loop may wait for input before the next step.
    pub fn timeout(&self) -> Duration {
        if self.running() {
            self.next_tick.saturating_duration_since(Instant::now())
        } else {
            IDLE_POLL
        }
    }

    /// Advances the game on a fixed clock, independent of key presses.
    pub fn tick(&mut self) {
        if !self.running() {
            return;
        }
        let now = Instant::now();
        if now < self.next_tick {
            return;
        }
        let Some(g) = self.game.as_mut() else {
            return;
        };
        g.step();
        let iv = g.interval();
        let ended = matches!(g.status(), Status::Dead | Status::Won);
        self.next_tick += iv;
        if self.next_tick < now {
            self.next_tick = now + iv;
        }
        if ended {
            self.finish();
        }
    }

    fn finish(&mut self) {
        let Some(g) = &self.game else {
            return;
        };
        let r = g.rules();
        let entry = ScoreEntry {
            score: g.score(),
            difficulty: r.difficulty,
            walls: r.walls,
            width: g.width() as u16,
            height: g.height() as u16,
            when: now_secs(),
        };
        let prev_best = self.store.best(r.difficulty, r.walls);
        let rank = self.store.record(entry);
        self.outcome = Some(Outcome {
            rank,
            new_best: entry.score > 0 && entry.score > prev_best.unwrap_or(0),
            prev_best,
        });
        self.ended_at = Some(Instant::now());
    }

    // ------------------------------------------------------------------ sizes

    fn fit_dims(&self) -> (usize, usize) {
        let w = (self.term.0.saturating_sub(2) / 2).clamp(MIN_W, MAX_W);
        let h = self.term.1.saturating_sub(3).clamp(MIN_H, MAX_H);
        (w as usize, h as usize)
    }

    fn target_dims(&self) -> (usize, usize) {
        let s = &self.store.settings;
        if s.fit {
            self.fit_dims()
        } else {
            (s.width as usize, s.height as usize)
        }
    }

    fn too_small(&self) -> bool {
        self.game.as_ref().is_some_and(|g| {
            let (nw, nh) = needed(g.width(), g.height());
            self.term.0 < nw || self.term.1 < nh
        })
    }

    /// Called every frame with the terminal size, and on resize events.
    pub fn resize(&mut self, w: u16, h: u16) {
        if (w, h) == self.term {
            return;
        }
        self.term = (w, h);
        if self.store.settings.fit {
            let (nw, nh) = self.fit_dims();
            let rules = self.store.settings.rules();
            if let Some(g) = self.game.as_mut() {
                match g.status() {
                    Status::Ready => {
                        if !g.resize(nw, nh) {
                            *g = Game::new(nw, nh, rules);
                        }
                    }
                    // If the snake is in the way of shrinking, the board stays
                    // and the game waits on the "too small" screen.
                    Status::Running => {
                        g.resize(nw, nh);
                    }
                    _ => {}
                }
            }
        }
        if self.too_small() && self.game.as_ref().is_some_and(|g| g.status() == Status::Running) {
            self.paused = true;
        }
    }

    // ------------------------------------------------------------------ input

    pub fn handle_event(&mut self, ev: Event) {
        match ev {
            Event::Key(k) if k.kind != KeyEventKind::Release => self.on_key(k),
            Event::Resize(w, h) => self.resize(w, h),
            Event::FocusLost
                if self.screen == Screen::Game
                    && self.game.as_ref().is_some_and(|g| g.status() == Status::Running)
                => {
                    self.paused = true;
                }
            _ => {}
        }
    }

    fn on_key(&mut self, k: KeyEvent) {
        let ch = match k.code {
            KeyCode::Char(c) => Some(c.to_ascii_lowercase()),
            _ => None,
        };
        let ctrl_c = ch == Some('c') && k.modifiers.contains(KeyModifiers::CONTROL);
        if ch == Some('q') || ctrl_c {
            self.quit = true;
            return;
        }
        match self.screen {
            Screen::Menu => self.menu_key(k.code, ch),
            Screen::Game => self.game_key(k.code, ch),
            Screen::Settings => self.settings_key(k, ch),
            Screen::Scores | Screen::Help => {
                if matches!(k.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Backspace)
                    || matches!(ch, Some(' ' | '?'))
                {
                    self.go_back();
                }
            }
        }
    }

    fn game_in_progress(&self) -> bool {
        self.game.as_ref().is_some_and(|g| g.status() == Status::Running)
    }

    fn menu_items(&self) -> Vec<MenuItem> {
        let mut v = Vec::new();
        if self.game_in_progress() {
            v.push(MenuItem::Resume);
        }
        v.extend([
            MenuItem::Play,
            MenuItem::Settings,
            MenuItem::Scores,
            MenuItem::Help,
            MenuItem::Quit,
        ]);
        v
    }

    fn menu_key(&mut self, code: KeyCode, ch: Option<char>) {
        let items = self.menu_items();
        let n = items.len();
        self.menu_idx = self.menu_idx.min(n - 1);
        if code == KeyCode::Esc {
            if self.game_in_progress() {
                self.screen = Screen::Game;
            } else {
                self.quit = true;
            }
            return;
        }
        if ch == Some('?') {
            self.open(Screen::Help);
            return;
        }
        match dir_of(code, ch) {
            Some(Dir::Up) => self.menu_idx = (self.menu_idx + n - 1) % n,
            Some(Dir::Down) => self.menu_idx = (self.menu_idx + 1) % n,
            Some(Dir::Right) => self.activate(items[self.menu_idx]),
            _ if code == KeyCode::Enter || ch == Some(' ') => self.activate(items[self.menu_idx]),
            _ => {}
        }
    }

    fn activate(&mut self, item: MenuItem) {
        match item {
            MenuItem::Resume => self.screen = Screen::Game,
            MenuItem::Play => self.new_game(),
            MenuItem::Settings => self.open(Screen::Settings),
            MenuItem::Scores => self.open(Screen::Scores),
            MenuItem::Help => self.open(Screen::Help),
            MenuItem::Quit => self.quit = true,
        }
    }

    fn game_key(&mut self, code: KeyCode, ch: Option<char>) {
        let Some(status) = self.game.as_ref().map(|g| g.status()) else {
            self.go_menu();
            return;
        };

        if matches!(status, Status::Dead | Status::Won) {
            if self.ended_at.is_some_and(|t| t.elapsed() < END_DELAY) {
                return;
            }
            match (code, ch) {
                (KeyCode::Enter, _) | (_, Some(' ' | 'r')) => self.new_game(),
                (KeyCode::Esc, _) | (_, Some('m')) => self.go_menu(),
                (_, Some('s')) => self.open(Screen::Settings),
                (_, Some('h')) => self.open(Screen::Scores),
                (_, Some('?')) => self.open(Screen::Help),
                _ => {}
            }
            return;
        }

        if self.paused || self.too_small() {
            match (code, ch) {
                (KeyCode::Esc | KeyCode::Enter, _) | (_, Some('p' | ' ')) => {
                    if !self.too_small() {
                        self.resume();
                    }
                }
                (_, Some('r')) => self.new_game(),
                (_, Some('s')) => self.open(Screen::Settings),
                (_, Some('h')) => self.open(Screen::Scores),
                (_, Some('?')) => self.open(Screen::Help),
                (_, Some('m')) => self.go_menu(),
                _ => {}
            }
            return;
        }

        if let Some(d) = dir_of(code, ch) {
            if let Some(g) = self.game.as_mut() {
                g.input(d);
                if status == Status::Ready && g.status() == Status::Running {
                    self.next_tick = Instant::now();
                }
            }
            return;
        }
        match (code, ch) {
            (KeyCode::Esc, _) | (_, Some('p' | ' ')) => self.paused = true,
            (_, Some('?')) => {
                self.paused = true;
                self.open(Screen::Help);
            }
            _ => {}
        }
    }

    fn setting_rows(&self) -> Vec<Row> {
        let mut v = vec![Row::Size];
        if !self.store.settings.fit {
            v.extend([Row::Width, Row::Height]);
        }
        v.extend([Row::Edges, Row::Speed, Row::SpeedUp, Row::Bonus, Row::Reset, Row::Back]);
        v
    }

    fn settings_key(&mut self, k: KeyEvent, ch: Option<char>) {
        if matches!(k.code, KeyCode::Esc | KeyCode::Backspace) {
            self.go_back();
            return;
        }
        let rows = self.setting_rows();
        let n = rows.len();
        self.settings_idx = self.settings_idx.min(n - 1);
        let row = rows[self.settings_idx];
        let step = if k.modifiers.contains(KeyModifiers::SHIFT) { 5 } else { 1 };
        match dir_of(k.code, ch) {
            Some(Dir::Up) => {
                self.settings_idx = (self.settings_idx + n - 1) % n;
                self.confirm_reset = false;
            }
            Some(Dir::Down) => {
                self.settings_idx = (self.settings_idx + 1) % n;
                self.confirm_reset = false;
            }
            Some(Dir::Left) => self.change(row, -step),
            Some(Dir::Right) => self.change(row, step),
            None if k.code == KeyCode::Enter || ch == Some(' ') => match row {
                Row::Reset => {
                    if self.confirm_reset {
                        self.store.clear_scores();
                        self.confirm_reset = false;
                        self.set_notice("High scores cleared");
                    } else {
                        self.confirm_reset = true;
                    }
                }
                Row::Back => self.go_back(),
                Row::Width | Row::Height => {}
                _ => self.change(row, 1),
            },
            None => {}
        }
    }

    fn change(&mut self, row: Row, delta: i32) {
        let (fw, fh) = self.fit_dims();
        let (fw, fh) = (fw as u16, fh as u16);
        let s = &mut self.store.settings;
        match row {
            Row::Size => {
                s.fit = !s.fit;
                if !s.fit {
                    s.width = s.width.min(fw);
                    s.height = s.height.min(fh);
                }
            }
            Row::Width => s.width = add_clamped(s.width, delta, MIN_W, fw),
            Row::Height => s.height = add_clamped(s.height, delta, MIN_H, fh),
            Row::Edges => s.walls = !s.walls,
            Row::Speed => {
                s.difficulty = if delta > 0 { s.difficulty.next() } else { s.difficulty.prev() }
            }
            Row::SpeedUp => s.speed_up = !s.speed_up,
            Row::Bonus => s.bonus = !s.bonus,
            Row::Reset | Row::Back => return,
        }
        self.store.save();
    }

    // ------------------------------------------------------------- navigation

    fn new_game(&mut self) {
        let (w, h) = self.target_dims();
        self.game = Some(Game::new(w, h, self.store.settings.rules()));
        self.paused = false;
        self.ended_at = None;
        self.outcome = None;
        self.screen = Screen::Game;
    }

    fn resume(&mut self) {
        self.paused = false;
        if let Some(g) = &self.game {
            self.next_tick = Instant::now() + g.interval();
        }
    }

    fn open(&mut self, s: Screen) {
        if matches!(self.screen, Screen::Game | Screen::Menu) {
            self.back = self.screen;
        }
        if s == Screen::Settings {
            self.settings_idx = 0;
        }
        self.confirm_reset = false;
        self.screen = s;
    }

    fn go_back(&mut self) {
        if self.screen == Screen::Settings {
            self.apply_settings_to_game();
        }
        self.screen = self.back;
    }

    fn go_menu(&mut self) {
        self.screen = Screen::Menu;
        self.menu_idx = 0;
    }

    /// A game that hasn't started picks up every change. A running game takes
    /// a new board size if the snake fits, and keeps its rules until the next
    /// game so scores stay comparable.
    fn apply_settings_to_game(&mut self) {
        let (w, h) = self.target_dims();
        let rules = self.store.settings.rules();
        let Some(g) = self.game.as_mut() else {
            return;
        };
        let mut notes = Vec::new();
        match g.status() {
            Status::Ready => *g = Game::new(w, h, rules),
            Status::Running => {
                if (w, h) != (g.width(), g.height()) && !g.resize(w, h) {
                    notes.push("the new board size");
                }
                if g.rules() != rules {
                    notes.push("gameplay changes");
                }
            }
            _ => {}
        }
        if !notes.is_empty() {
            self.set_notice(&format!("{} will apply to the next game", capitalize(&notes.join(" and "))));
        }
    }

    fn set_notice(&mut self, msg: &str) {
        self.notice = Some((msg.to_string(), Instant::now()));
    }

    // ---------------------------------------------------------------- drawing

    pub fn draw(&self, buf: &mut Buffer) {
        match self.screen {
            Screen::Menu => self.draw_menu(buf),
            Screen::Game => self.draw_game(buf),
            Screen::Settings => self.draw_settings(buf),
            Screen::Scores => self.draw_scores(buf),
            Screen::Help => self.draw_help(buf),
        }
    }

    /// One line of key hints, replaced by a notice for a few seconds.
    fn footer(&self, buf: &mut Buffer, y: u16, text: &str) {
        let w = buf.width();
        if let Some((msg, at)) = &self.notice {
            if at.elapsed() < NOTICE_TIME {
                buf.text_centered(0, w, y, &truncate(msg, w as usize), Style::fg(GOLD).bold());
                return;
            }
        }
        buf.text_centered(0, w, y, &truncate(text, w as usize), Style::fg(MUTED));
    }

    fn draw_menu(&self, buf: &mut Buffer) {
        let items = self.menu_items();
        let in_progress = self.game_in_progress();
        let n = items.len() as u16;
        let (w, h) = (46, n + 10);
        let (x, y) = centered(buf, w, h);
        buf.frame(x, y, w, h, &ROUND, Style::fg(MUTED));
        buf.text_centered(x, w, y + 2, "S N A K E", Style::fg(ACCENT).bold());
        buf.text_centered(x, w, y + 3, "a snake game for your terminal", Style::fg(MUTED));

        let sel = self.menu_idx.min(items.len() - 1);
        for (i, item) in items.iter().enumerate() {
            let label = item.label(in_progress);
            let row = y + 5 + i as u16;
            if i == sel {
                buf.text_centered(x, w, row, &format!("› {} ‹", label), Style::fg(ACCENT).bold());
            } else {
                buf.text_centered(x, w, row, label, Style::DEFAULT);
            }
        }

        let s = &self.store.settings;
        let mode = format!("{}, {}", s.difficulty.name(), edges_name(s.walls));
        let best = match self.store.best(s.difficulty, s.walls) {
            Some(b) => format!("Best {} ({})", b, mode),
            None => format!("No high score yet ({})", mode),
        };
        buf.text_centered(x, w, y + 6 + n, &best, Style::fg(GOLD));
        if let Some(l) = &self.store.last {
            let last = format!("Last game {} ({}, {})", l.score, l.difficulty.name(), edges_name(l.walls));
            buf.text_centered(x, w, y + 7 + n, &last, Style::fg(MUTED));
        }

        self.footer(
            buf,
            buf.height().saturating_sub(1),
            "↑↓ select · Enter choose · ? controls · Q quit",
        );
    }

    fn draw_settings(&self, buf: &mut Buffer) {
        let s = &self.store.settings;
        let rows = self.setting_rows();
        let sel = self.settings_idx.min(rows.len() - 1);
        let (fw, fh) = self.fit_dims();
        let from_game = self.back == Screen::Game && self.game_in_progress();
        let notes: u16 = if from_game { 2 } else { 0 };
        let (w, h) = (62, rows.len() as u16 + notes + 9);
        let (x, y) = centered(buf, w, h);
        buf.frame(x, y, w, h, &ROUND, Style::fg(MUTED));
        buf.text_centered(x, w, y + 1, " Settings ", Style::DEFAULT.bold());

        let on_off = |b: bool| if b { "On" } else { "Off" }.to_string();
        for (i, row) in rows.iter().enumerate() {
            let (label, value, warn) = match row {
                Row::Size => (
                    "Board size",
                    if s.fit { format!("Fit terminal ({}×{})", fw, fh) } else { "Custom".into() },
                    false,
                ),
                Row::Width => ("  Width", format!("{} cells", s.width), s.width as usize > fw),
                Row::Height => ("  Height", format!("{} rows", s.height), s.height as usize > fh),
                Row::Edges => (
                    "Edges",
                    if s.walls { "Walls (deadly)".into() } else { "Wrap around".into() },
                    false,
                ),
                Row::Speed => ("Speed", s.difficulty.name().into(), false),
                Row::SpeedUp => ("Speed up as you eat", on_off(s.speed_up), false),
                Row::Bonus => ("Gold bonus apples (+5)", on_off(s.bonus), false),
                Row::Reset => (
                    "Reset high scores",
                    if self.confirm_reset { "Enter again to confirm".into() } else { String::new() },
                    self.confirm_reset,
                ),
                Row::Back => ("Back", String::new(), false),
            };
            let ry = y + 3 + i as u16;
            let selected = i == sel;
            let label_style = if selected { Style::fg(ACCENT).bold() } else { Style::DEFAULT };
            buf.text(x + 3, ry, if selected { "›" } else { " " }, label_style);
            buf.text(x + 5, ry, label, label_style);
            if !value.is_empty() {
                let v = if selected && !matches!(row, Row::Reset) {
                    format!("‹ {} ›", value)
                } else {
                    format!("  {}", value)
                };
                let vs = if warn {
                    Style::fg(RED).bold()
                } else if selected {
                    Style::fg(ACCENT).bold()
                } else {
                    Style::DEFAULT
                };
                buf.text(x + 31, ry, &v, vs);
                if warn && matches!(row, Row::Width | Row::Height) {
                    buf.text(x + 31 + v.chars().count() as u16 + 1, ry, "too big", Style::fg(RED));
                }
            }
        }

        let mut ny = y + 4 + rows.len() as u16;
        let inner = (w - 6) as usize;
        if from_game {
            for line in [
                "From a paused game: board size changes apply now if the",
                "snake fits. Gameplay changes apply to the next game.",
            ] {
                buf.text(x + 3, ny, &truncate(line, inner), Style::fg(GOLD));
                ny += 1;
            }
        }
        ny += 1;
        match &self.store.save_error {
            Some(e) => {
                buf.text(x + 3, ny, "Couldn't save settings:", Style::fg(RED).bold());
                buf.text(x + 3, ny + 1, &truncate(e, inner), Style::fg(RED));
            }
            None => {
                buf.text(x + 3, ny, "Saved automatically to", Style::fg(MUTED));
                buf.text(x + 3, ny + 1, &truncate(&self.store.path_display(), inner), Style::fg(MUTED));
            }
        }

        self.footer(
            buf,
            buf.height().saturating_sub(1),
            "↑↓ select · ←→ change (Shift ×5) · Enter toggle · Esc back",
        );
    }

    fn draw_scores(&self, buf: &mut Buffer) {
        let scores = &self.store.scores;
        let (w, h) = (60, 18);
        let (x, y) = centered(buf, w, h);
        buf.frame(x, y, w, h, &ROUND, Style::fg(MUTED));
        buf.text_centered(x, w, y + 1, " High scores ", Style::DEFAULT.bold());

        let row = |rank: &str, score: &str, speed: &str, edges: &str, board: &str, date: &str| {
            format!("{:>3}  {:>5}  {:<7} {:<6} {:>8}  {:<10}", rank, score, speed, edges, board, date)
        };
        let tx = x + 4;
        buf.text(tx, y + 3, &row("#", "Score", "Speed", "Edges", "Board", "Date"), Style::fg(MUTED).bold());
        if scores.is_empty() {
            buf.text_centered(x, w, y + 5, "No scores yet. Go eat some apples!", Style::fg(MUTED));
        }
        for (i, e) in scores.iter().enumerate() {
            let line = row(
                &(i + 1).to_string(),
                &e.score.to_string(),
                e.difficulty.name(),
                edges_name(e.walls),
                &format!("{}×{}", e.width, e.height),
                &format_date(e.when),
            );
            let style = if self.store.last.as_ref() == Some(e) {
                Style::fg(GOLD).bold()
            } else if i == 0 {
                Style::fg(ACCENT).bold()
            } else {
                Style::DEFAULT
            };
            buf.text(tx, y + 4 + i as u16, &line, style);
        }
        if let Some(l) = &self.store.last {
            let s = format!(
                "Last game: {} ({}, {}, {}×{})",
                l.score,
                l.difficulty.name(),
                edges_name(l.walls),
                l.width,
                l.height
            );
            buf.text_centered(x, w, y + h - 2, &s, Style::fg(MUTED));
        }
        self.footer(buf, buf.height().saturating_sub(1), "Esc back · Q quit");
    }

    fn draw_help(&self, buf: &mut Buffer) {
        let keys: &[(&str, &str)] = &[
            (MOVE_KEYS, "Move (any direction starts a game)"),
            ("P  or  Space", "Pause / resume"),
            ("Esc", "Pause in game, back in menus"),
            ("R", "Restart          (paused / game over)"),
            ("S", "Settings         (paused / game over)"),
            ("H", "High scores      (paused / game over)"),
            ("M", "Main menu        (paused / game over)"),
            ("?", "This screen"),
            ("Q  or  Ctrl+C", "Quit"),
            ("", ""),
            ("↑↓  Enter", "Choose in menus"),
            ("←→", "Change a setting (Shift: ×5)"),
        ];
        let (w, h) = (66, keys.len() as u16 + 10);
        let (x, y) = centered(buf, w, h);
        buf.frame(x, y, w, h, &ROUND, Style::fg(MUTED));
        buf.text_centered(x, w, y + 1, " Controls ", Style::DEFAULT.bold());
        for (i, (k, d)) in keys.iter().enumerate() {
            let ry = y + 3 + i as u16;
            buf.text(x + 4, ry, k, Style::fg(ACCENT).bold());
            buf.text(x + 26, ry, d, Style::DEFAULT);
        }
        let ty = y + 4 + keys.len() as u16;
        buf.text(x + 4, ty, "Red apple +1. Gold apple +5, but it vanishes, so hurry.", Style::fg(MUTED));
        buf.text(x + 4, ty + 1, "Wrap: go through an edge to the other side.", Style::fg(MUTED));
        buf.text(x + 4, ty + 2, "Walls: touching an edge ends the game.", Style::fg(MUTED));
        buf.text(x + 4, ty + 3, "Losing window focus pauses the game.", Style::fg(MUTED));
        self.footer(buf, buf.height().saturating_sub(1), "Esc back · Q quit");
    }

    fn draw_game(&self, buf: &mut Buffer) {
        let Some(g) = &self.game else {
            return;
        };
        let (tw, th) = (buf.width(), buf.height());

        if self.too_small() {
            let (nw, nh) = needed(g.width(), g.height());
            let lines = [
                ("Window too small".to_string(), Style::fg(RED).bold()),
                (
                    format!("Board needs {}×{}, window is {}×{}", nw, nh, tw, th),
                    Style::DEFAULT,
                ),
                ("Enlarge the window to keep playing".into(), Style::DEFAULT),
                ("S settings · R new game · Q quit".into(), Style::fg(MUTED)),
            ];
            let y0 = (th / 2).saturating_sub(2);
            for (i, (s, st)) in lines.iter().enumerate() {
                buf.text_centered(0, tw, y0 + i as u16, &truncate(s, tw as usize), *st);
            }
            return;
        }

        let (gw, gh) = (g.width() as u16, g.height() as u16);
        let (ow, oh) = (gw * 2 + 2, gh + 2);
        let x0 = (tw - ow) / 2;
        let y0 = (th - oh - 1) / 2;
        let rules = g.rules();
        let status = g.status();
        let ended = matches!(status, Status::Dead | Status::Won);
        let show_end = ended && self.ended_at.is_none_or(|t| t.elapsed() >= END_DELAY);
        let dim = self.paused || show_end;

        // Solid frame for deadly walls, dashed for wrap-around edges.
        let (bx, border) = if rules.walls {
            (&HEAVY, Style::fg(WALL).bold())
        } else {
            (&DASHED, Style::fg(MUTED))
        };
        buf.frame(x0, y0, ow, oh, bx, dimmed(border, dim));

        let best = self.store.best(rules.difficulty, rules.walls).unwrap_or(0).max(g.score());
        let titles = [
            format!(
                " Score {} · Best {} · {} · {} ",
                g.score(),
                best,
                rules.difficulty.name(),
                edges_name(rules.walls)
            ),
            format!(" Score {} · Best {} ", g.score(), best),
            format!(" {} ", g.score()),
        ];
        let title = titles
            .iter()
            .find(|t| t.chars().count() + 4 <= ow as usize)
            .unwrap_or(&titles[2]);
        buf.text_centered(x0, ow, y0, title, dimmed(Style::DEFAULT.bold(), dim));

        let len = g.length();
        let ttl = g.bonus_ttl();
        for y in 0..g.height() {
            for x in 0..g.width() {
                let (ch, st) = if g.crash() == Some((x, y)) {
                    ('×', Style::fg(WHITE).on(RED).bold())
                } else {
                    match g.tile(x, y) {
                        Tile::Snake(_) if (x, y) == g.head() => ('•', Style::fg(EYES).on(HEAD)),
                        Tile::Snake(v) => (' ', Style::DEFAULT.on(body_color(v, len))),
                        Tile::Apple => (' ', Style::DEFAULT.on(RED)),
                        // Blinks during its last few steps.
                        Tile::Bonus if ttl > BONUS_TTL / 4 || ttl % 2 == 0 => {
                            (' ', Style::DEFAULT.on(GOLD))
                        }
                        _ => (' ', Style::DEFAULT),
                    }
                };
                let st = dimmed(st, dim);
                let sx = x0 + 1 + 2 * x as u16;
                let sy = y0 + 1 + y as u16;
                buf.set(sx, sy, ch, st);
                buf.set(sx + 1, sy, ch, st);
            }
        }

        let (cx, cy) = (x0 + ow / 2, y0 + oh / 2);
        let fy = y0 + oh;
        if show_end {
            let mut lines = vec![];
            if status == Status::Won {
                lines.push(("YOU FILLED THE BOARD!".to_string(), Style::fg(GOLD).bold()));
            } else {
                lines.push(("GAME OVER".to_string(), Style::fg(RED).bold()));
            }
            lines.push((String::new(), Style::DEFAULT));
            lines.push((format!("Score {}", g.score()), Style::DEFAULT.bold()));
            if let Some(o) = &self.outcome {
                let mode = format!("{}, {}", rules.difficulty.name(), edges_name(rules.walls));
                if o.new_best {
                    lines.push((format!("New best for {}!", mode), Style::fg(GOLD).bold()));
                } else if let Some(r) = o.rank {
                    lines.push((format!("#{} on the high score list", r), Style::fg(ACCENT)));
                } else if let Some(b) = o.prev_best {
                    lines.push((format!("Best {} ({})", b, mode), Style::fg(MUTED)));
                }
            }
            lines.push((String::new(), Style::DEFAULT));
            lines.extend(key_lines(&[
                ("R / Enter", "play again"),
                ("S", "settings"),
                ("H", "high scores"),
                ("M", "main menu"),
                ("Q", "quit"),
            ]));
            let compact = [lines[0].clone(), (format!("Score {}", g.score()), Style::DEFAULT.bold())];
            fit_panel(buf, (ow, oh), cx, cy, &lines, &compact);
            self.footer(buf, fy, "R play again · S settings · H scores · M menu · Q quit");
        } else if ended {
            self.footer(buf, fy, "");
        } else if self.paused {
            let mut lines = vec![
                ("PAUSED".to_string(), Style::fg(GOLD).bold()),
                (String::new(), Style::DEFAULT),
            ];
            lines.extend(key_lines(&[
                ("P / Space / Esc", "resume"),
                ("R", "restart"),
                ("S", "settings"),
                ("H", "high scores"),
                ("?", "controls"),
                ("M", "main menu"),
                ("Q", "quit"),
            ]));
            let compact = [lines[0].clone(), ("P to resume".to_string(), Style::DEFAULT)];
            fit_panel(buf, (ow, oh), cx, cy, &lines, &compact);
            self.footer(buf, fy, "P resume · R restart · S settings · H scores · M menu · Q quit");
        } else if status == Status::Ready {
            let edges = if rules.walls { "Edges are deadly walls." } else { "Edges wrap around." };
            let lines = [
                (format!("Press {} to start", MOVE_KEYS), Style::DEFAULT.bold()),
                (format!("{}  P pauses.", edges), Style::fg(MUTED)),
            ];
            panel(buf, cx, y0 + 1 + gh / 4, &lines, false);
            self.footer(buf, fy, &format!("{} start · P pause · ? controls · Q quit", MOVE_KEYS));
        } else {
            self.footer(buf, fy, &format!("{} move · P pause · ? controls · Q quit", MOVE_KEYS));
        }
    }
}

/// Window size needed to show a board of `w` x `h` cells, plus its footer.
fn needed(w: usize, h: usize) -> (u16, u16) {
    ((w * 2 + 2) as u16, (h + 3) as u16)
}

fn centered(buf: &Buffer, w: u16, h: u16) -> (u16, u16) {
    (
        buf.width().saturating_sub(w) / 2,
        buf.height().saturating_sub(1).saturating_sub(h) / 2,
    )
}

/// Shows `full` if it fits inside a board of outer size `area`, else `compact`.
fn fit_panel(
    buf: &mut Buffer,
    area: (u16, u16),
    cx: u16,
    cy: u16,
    full: &[(String, Style)],
    compact: &[(String, Style)],
) {
    let width = |l: &[(String, Style)]| l.iter().map(|(s, _)| s.chars().count()).max().unwrap_or(0) as u16 + 6;
    if width(full) <= area.0 && full.len() as u16 + 4 <= area.1 {
        panel(buf, cx, cy, full, true);
    } else {
        panel(buf, cx, cy, compact, false);
    }
}

/// A bordered box centered on (cx, cy).
fn panel(buf: &mut Buffer, cx: u16, cy: u16, lines: &[(String, Style)], pad: bool) {
    let inner = lines.iter().map(|(s, _)| s.chars().count()).max().unwrap_or(0) as u16;
    let pad_y = if pad { 1 } else { 0 };
    let w = (inner + 6).min(buf.width());
    let h = lines.len() as u16 + 2 + 2 * pad_y;
    let x = cx.saturating_sub(w / 2);
    let y = cy.saturating_sub(h / 2);
    buf.fill(x, y, w, h, Style::DEFAULT);
    buf.frame(x, y, w, h, &ROUND, Style::fg(MUTED));
    for (i, (s, st)) in lines.iter().enumerate() {
        buf.text_centered(x, w, y + 1 + pad_y + i as u16, s, *st);
    }
}

/// "key   description" lines padded to one width, so they line up when centered.
fn key_lines(keys: &[(&str, &str)]) -> Vec<(String, Style)> {
    let kw = keys.iter().map(|(k, _)| k.chars().count()).max().unwrap_or(0);
    let lines: Vec<String> = keys
        .iter()
        .map(|(k, d)| format!("{:<kw$}   {}", k, d, kw = kw))
        .collect();
    let lw = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    lines
        .into_iter()
        .map(|l| (format!("{:<lw$}", l, lw = lw), Style::DEFAULT))
        .collect()
}

fn dir_of(code: KeyCode, ch: Option<char>) -> Option<Dir> {
    match code {
        KeyCode::Up => Some(Dir::Up),
        KeyCode::Down => Some(Dir::Down),
        KeyCode::Left => Some(Dir::Left),
        KeyCode::Right => Some(Dir::Right),
        _ => match ch {
            Some('w' | 'k') => Some(Dir::Up),
            Some('s' | 'j') => Some(Dir::Down),
            Some('a' | 'h') => Some(Dir::Left),
            Some('d' | 'l') => Some(Dir::Right),
            _ => None,
        },
    }
}

fn add_clamped(v: u16, delta: i32, lo: u16, hi: u16) -> u16 {
    (v as i32 + delta).clamp(lo as i32, hi.max(lo) as i32) as u16
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Green near the head fading to yellow at the tail.
fn body_color(v: u32, len: u32) -> Color {
    let t = v as f32 / len.max(1) as f32;
    let mix = |tail: u8, neck: u8| (tail as f32 + (neck as f32 - tail as f32) * t) as u8;
    Color::Rgb {
        r: mix(230, 60),
        g: mix(220, 170),
        b: mix(70, 60),
    }
}

fn dim_color(c: Color) -> Color {
    match c {
        Color::Rgb { r, g, b } => Color::Rgb { r: r / 3, g: g / 3, b: b / 3 },
        other => other,
    }
}

fn dimmed(st: Style, dim: bool) -> Style {
    if !dim {
        return st;
    }
    Style {
        fg: dim_color(st.fg),
        bg: dim_color(st.bg),
        bold: false,
    }
}
