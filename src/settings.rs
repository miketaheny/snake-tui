//! Game options and high scores, persisted to a small text file.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MIN_W: u16 = 10;
pub const MIN_H: u16 = 6;
pub const MAX_W: u16 = 300;
pub const MAX_H: u16 = 150;
pub const MAX_SCORES: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Difficulty {
    Easy,
    Normal,
    Hard,
}

impl Difficulty {
    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Easy => "Easy",
            Difficulty::Normal => "Normal",
            Difficulty::Hard => "Hard",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Difficulty::Easy => "easy",
            Difficulty::Normal => "normal",
            Difficulty::Hard => "hard",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "easy" => Some(Difficulty::Easy),
            "normal" => Some(Difficulty::Normal),
            "hard" => Some(Difficulty::Hard),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Difficulty::Easy => Difficulty::Normal,
            Difficulty::Normal => Difficulty::Hard,
            Difficulty::Hard => Difficulty::Easy,
        }
    }

    pub fn prev(self) -> Self {
        self.next().next()
    }

    /// Milliseconds per step at the start of a game.
    pub fn base_ms(self) -> f64 {
        match self {
            Difficulty::Easy => 160.0,
            Difficulty::Normal => 115.0,
            Difficulty::Hard => 80.0,
        }
    }

    /// Fastest the game gets when "speed up" is on.
    pub fn floor_ms(self) -> f64 {
        match self {
            Difficulty::Easy => 90.0,
            Difficulty::Normal => 60.0,
            Difficulty::Hard => 40.0,
        }
    }
}

/// The parts of the settings that change how a game plays. A game keeps the
/// rules it started with, so scores stay comparable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rules {
    pub walls: bool,
    pub difficulty: Difficulty,
    pub speed_up: bool,
    pub bonus: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    /// Board fills the terminal.
    pub fit: bool,
    /// Custom board size in cells, used when `fit` is off.
    pub width: u16,
    pub height: u16,
    pub walls: bool,
    pub difficulty: Difficulty,
    pub speed_up: bool,
    pub bonus: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fit: true,
            width: 30,
            height: 16,
            walls: false,
            difficulty: Difficulty::Normal,
            speed_up: true,
            bonus: true,
        }
    }
}

impl Settings {
    pub fn rules(&self) -> Rules {
        Rules {
            walls: self.walls,
            difficulty: self.difficulty,
            speed_up: self.speed_up,
            bonus: self.bonus,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ScoreEntry {
    pub score: u32,
    pub difficulty: Difficulty,
    pub walls: bool,
    pub width: u16,
    pub height: u16,
    /// Unix seconds.
    pub when: u64,
}

impl ScoreEntry {
    fn encode(&self) -> String {
        format!(
            "{},{},{},{},{},{}",
            self.score,
            self.difficulty.key(),
            edges_key(self.walls),
            self.width,
            self.height,
            self.when
        )
    }

    fn decode(s: &str) -> Option<Self> {
        let p: Vec<&str> = s.split(',').map(str::trim).collect();
        if p.len() != 6 {
            return None;
        }
        Some(Self {
            score: p[0].parse().ok()?,
            difficulty: Difficulty::parse(p[1])?,
            walls: parse_edges(p[2])?,
            width: p[3].parse().ok()?,
            height: p[4].parse().ok()?,
            when: p[5].parse().ok()?,
        })
    }
}

pub fn edges_name(walls: bool) -> &'static str {
    if walls {
        "Walls"
    } else {
        "Wrap"
    }
}

fn edges_key(walls: bool) -> &'static str {
    if walls {
        "walls"
    } else {
        "wrap"
    }
}

fn parse_edges(s: &str) -> Option<bool> {
    match s {
        "walls" => Some(true),
        "wrap" => Some(false),
        _ => None,
    }
}

fn parse_bool(s: &str) -> Option<bool> {
    match s {
        "true" | "on" | "yes" | "1" => Some(true),
        "false" | "off" | "no" | "0" => Some(false),
        _ => None,
    }
}

pub struct Store {
    pub settings: Settings,
    /// Top scores across all modes, best first.
    pub scores: Vec<ScoreEntry>,
    /// Best score for each (difficulty, walls) mode.
    bests: Vec<(Difficulty, bool, u32)>,
    pub last: Option<ScoreEntry>,
    path: Option<PathBuf>,
    pub save_error: Option<String>,
}

impl Store {
    pub fn load() -> Self {
        let mut store = Store {
            settings: Settings::default(),
            scores: Vec::new(),
            bests: Vec::new(),
            last: None,
            path: data_dir().map(|d| d.join("state.txt")),
            save_error: None,
        };
        let Some(text) = store.path.as_ref().and_then(|p| fs::read_to_string(p).ok()) else {
            return store;
        };

        let s = &mut store.settings;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            let val = val.trim();
            match key.trim() {
                "fit" => s.fit = parse_bool(val).unwrap_or(s.fit),
                "width" => {
                    if let Ok(v) = val.parse::<u16>() {
                        s.width = v.clamp(MIN_W, MAX_W);
                    }
                }
                "height" => {
                    if let Ok(v) = val.parse::<u16>() {
                        s.height = v.clamp(MIN_H, MAX_H);
                    }
                }
                "edges" => s.walls = parse_edges(val).unwrap_or(s.walls),
                "difficulty" => s.difficulty = Difficulty::parse(val).unwrap_or(s.difficulty),
                "speed_up" => s.speed_up = parse_bool(val).unwrap_or(s.speed_up),
                "bonus" => s.bonus = parse_bool(val).unwrap_or(s.bonus),
                "score" => store.scores.extend(ScoreEntry::decode(val)),
                "last" => store.last = ScoreEntry::decode(val),
                "best" => {
                    let p: Vec<&str> = val.split(',').map(str::trim).collect();
                    if let [d, e, n] = p[..] {
                        if let (Some(d), Some(e), Ok(n)) =
                            (Difficulty::parse(d), parse_edges(e), n.parse())
                        {
                            store.bests.push((d, e, n));
                        }
                    }
                }
                _ => {}
            }
        }
        sort_scores(&mut store.scores);
        // Older files may hold scores without a matching best entry.
        for e in store.scores.clone() {
            store.bump_best(&e);
        }
        store
    }

    pub fn save(&mut self) {
        let Some(path) = &self.path else {
            return;
        };
        let s = &self.settings;
        let mut out = String::from("# snake-tui settings and scores\n");
        out += &format!("fit={}\n", s.fit);
        out += &format!("width={}\nheight={}\n", s.width, s.height);
        out += &format!("edges={}\n", edges_key(s.walls));
        out += &format!("difficulty={}\n", s.difficulty.key());
        out += &format!("speed_up={}\nbonus={}\n", s.speed_up, s.bonus);
        if let Some(l) = &self.last {
            out += &format!("last={}\n", l.encode());
        }
        for (d, w, n) in &self.bests {
            out += &format!("best={},{},{}\n", d.key(), edges_key(*w), n);
        }
        for e in &self.scores {
            out += &format!("score={}\n", e.encode());
        }

        let result = (|| -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            let tmp = path.with_extension("tmp");
            fs::write(&tmp, out)?;
            fs::rename(&tmp, path)
        })();
        self.save_error = result.err().map(|e| e.to_string());
    }

    /// Records a finished game and saves. Returns its place on the high score
    /// list (1-based), if it made the list.
    pub fn record(&mut self, entry: ScoreEntry) -> Option<usize> {
        self.last = Some(entry);
        let mut rank = None;
        if entry.score > 0 {
            self.bump_best(&entry);
            self.scores.push(entry);
            sort_scores(&mut self.scores);
            self.scores.truncate(MAX_SCORES);
            rank = self.scores.iter().position(|e| *e == entry).map(|i| i + 1);
        }
        self.save();
        rank
    }

    pub fn best(&self, difficulty: Difficulty, walls: bool) -> Option<u32> {
        self.bests
            .iter()
            .find(|(d, w, _)| *d == difficulty && *w == walls)
            .map(|b| b.2)
    }

    pub fn clear_scores(&mut self) {
        self.scores.clear();
        self.bests.clear();
        self.last = None;
        self.save();
    }

    fn bump_best(&mut self, e: &ScoreEntry) {
        match self
            .bests
            .iter_mut()
            .find(|(d, w, _)| *d == e.difficulty && *w == e.walls)
        {
            Some(b) => b.2 = b.2.max(e.score),
            None => self.bests.push((e.difficulty, e.walls, e.score)),
        }
    }

    pub fn path_display(&self) -> String {
        let Some(p) = &self.path else {
            return "nowhere (no home directory found)".into();
        };
        let s = p.display().to_string();
        match env::var("HOME") {
            Ok(home) if !home.is_empty() && s.starts_with(&home) => format!("~{}", &s[home.len()..]),
            _ => s,
        }
    }
}

fn sort_scores(v: &mut [ScoreEntry]) {
    // Highest first; on a tie the earlier game ranks higher.
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.when.cmp(&b.when)));
}

fn data_dir() -> Option<PathBuf> {
    if let Some(x) = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(x).join("snake-tui"));
    }
    if cfg!(windows) {
        return env::var_os("APPDATA").map(|a| PathBuf::from(a).join("snake-tui"));
    }
    let home = PathBuf::from(env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        Some(home.join("Library/Application Support/snake-tui"))
    } else {
        Some(home.join(".config/snake-tui"))
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Formats Unix seconds as a UTC `YYYY-MM-DD` date.
pub fn format_date(secs: u64) -> String {
    // Howard Hinnant's civil-from-days algorithm.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02}", y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_formatting() {
        assert_eq!(format_date(0), "1970-01-01");
        assert_eq!(format_date(951_782_400), "2000-02-29");
        assert_eq!(format_date(1_798_675_200), "2026-12-31");
    }

    #[test]
    fn score_round_trip() {
        let e = ScoreEntry {
            score: 42,
            difficulty: Difficulty::Hard,
            walls: true,
            width: 40,
            height: 20,
            when: 123,
        };
        assert_eq!(ScoreEntry::decode(&e.encode()), Some(e));
    }
}
