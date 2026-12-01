//! Snake game rules. Knows nothing about the terminal.

use crate::settings::Rules;
use rand::Rng;
use std::collections::VecDeque;
use std::time::Duration;

pub const START_LEN: u32 = 3;
const BONUS_POINTS: u32 = 5;
/// Steps a bonus apple stays on the board.
pub const BONUS_TTL: u32 = 45;
const BONUS_CHANCE: f64 = 0.2;
/// Turns buffered ahead of the snake, so quick combos aren't dropped.
const QUEUE_MAX: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    pub fn opposite(self) -> Dir {
        match self {
            Dir::Up => Dir::Down,
            Dir::Down => Dir::Up,
            Dir::Left => Dir::Right,
            Dir::Right => Dir::Left,
        }
    }

    fn delta(self) -> (i32, i32) {
        match self {
            Dir::Up => (0, -1),
            Dir::Down => (0, 1),
            Dir::Left => (-1, 0),
            Dir::Right => (1, 0),
        }
    }
}

/// `Snake(n)`: n is how many more steps this segment stays on the board.
/// The head holds the snake's length and the tail holds 1.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tile {
    Free,
    Snake(u32),
    Apple,
    Bonus,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// Waiting for the first direction key.
    Ready,
    Running,
    Dead,
    /// The snake filled the board.
    Won,
}

pub struct Game {
    w: usize,
    h: usize,
    field: Vec<Vec<Tile>>,
    head: (usize, usize),
    length: u32,
    dir: Dir,
    queue: VecDeque<Dir>,
    status: Status,
    score: u32,
    apples: u32,
    bonus_ttl: u32,
    crash: Option<(usize, usize)>,
    rules: Rules,
}

impl Game {
    /// `w` must be at least `START_LEN + 2` and `h` at least 1.
    pub fn new(w: usize, h: usize, rules: Rules) -> Self {
        let head = (w / 2, h / 2);
        let mut g = Self {
            w,
            h,
            field: vec![vec![Tile::Free; w]; h],
            head,
            length: START_LEN,
            dir: Dir::Right,
            queue: VecDeque::new(),
            status: Status::Ready,
            score: 0,
            apples: 0,
            bonus_ttl: 0,
            crash: None,
            rules,
        };
        for i in 0..START_LEN {
            g.field[head.1][head.0 - i as usize] = Tile::Snake(START_LEN - i);
        }
        g.spawn(Tile::Apple);
        g
    }

    pub fn width(&self) -> usize {
        self.w
    }
    pub fn height(&self) -> usize {
        self.h
    }
    pub fn tile(&self, x: usize, y: usize) -> Tile {
        self.field[y][x]
    }
    pub fn head(&self) -> (usize, usize) {
        self.head
    }
    pub fn length(&self) -> u32 {
        self.length
    }
    pub fn status(&self) -> Status {
        self.status
    }
    pub fn score(&self) -> u32 {
        self.score
    }
    pub fn rules(&self) -> Rules {
        self.rules
    }
    pub fn crash(&self) -> Option<(usize, usize)> {
        self.crash
    }
    pub fn bonus_ttl(&self) -> u32 {
        self.bonus_ttl
    }

    /// Queues a turn. Turns are checked against the last queued direction,
    /// so pressing Up then Left quickly can't reverse into the body.
    pub fn input(&mut self, d: Dir) {
        match self.status {
            Status::Ready => {
                if d == self.dir.opposite() {
                    return;
                }
                self.status = Status::Running;
                self.queue.clear();
                self.queue.push_back(d);
            }
            Status::Running => {
                let last = self.queue.back().copied().unwrap_or(self.dir);
                if d == last || d == last.opposite() || self.queue.len() >= QUEUE_MAX {
                    return;
                }
                self.queue.push_back(d);
            }
            _ => {}
        }
    }

    /// Time between steps at the current score.
    pub fn interval(&self) -> Duration {
        let d = self.rules.difficulty;
        let mut ms = d.base_ms();
        if self.rules.speed_up {
            ms *= 0.96f64.powi((self.apples / 3) as i32);
        }
        Duration::from_millis(ms.max(d.floor_ms()) as u64)
    }

    pub fn step(&mut self) {
        if self.status != Status::Running {
            return;
        }
        if let Some(d) = self.queue.pop_front() {
            self.dir = d;
        }

        let (dx, dy) = self.dir.delta();
        let (nx, ny) = (self.head.0 as i32 + dx, self.head.1 as i32 + dy);
        let (w, h) = (self.w as i32, self.h as i32);
        if self.rules.walls && (nx < 0 || ny < 0 || nx >= w || ny >= h) {
            self.status = Status::Dead;
            self.crash = Some(self.head);
            return;
        }
        let (nx, ny) = (nx.rem_euclid(w) as usize, ny.rem_euclid(h) as usize);

        let target = self.field[ny][nx];
        // The tail (1) moves out of the way this step, so it's safe to enter.
        if let Tile::Snake(v) = target {
            if v > 1 {
                self.status = Status::Dead;
                self.crash = Some((nx, ny));
                return;
            }
        }

        let eating = matches!(target, Tile::Apple | Tile::Bonus);
        if eating {
            // Tail stays put this step, which is how the snake grows.
            self.length += 1;
        } else {
            for row in self.field.iter_mut() {
                for t in row.iter_mut() {
                    if let Tile::Snake(v) = *t {
                        *t = if v <= 1 { Tile::Free } else { Tile::Snake(v - 1) };
                    }
                }
            }
        }
        self.field[ny][nx] = Tile::Snake(self.length);
        self.head = (nx, ny);

        if self.bonus_ttl > 0 {
            self.bonus_ttl -= 1;
            if self.bonus_ttl == 0 {
                self.remove(Tile::Bonus);
            }
        }

        match target {
            Tile::Apple => {
                self.score += 1;
                self.apples += 1;
                if !self.spawn(Tile::Apple) {
                    self.status = Status::Won;
                    return;
                }
                if self.rules.bonus
                    && self.bonus_ttl == 0
                    && rand::rng().random_bool(BONUS_CHANCE)
                    && self.spawn(Tile::Bonus)
                {
                    self.bonus_ttl = BONUS_TTL;
                }
            }
            Tile::Bonus => {
                self.score += BONUS_POINTS;
                self.bonus_ttl = 0;
                if !self.has(Tile::Apple) && !self.spawn(Tile::Apple) {
                    self.status = Status::Won;
                }
            }
            _ => {}
        }
    }

    /// Changes the board size, keeping the snake where it is. New space is
    /// added on the right and bottom. Fails if shrinking would cut the snake.
    pub fn resize(&mut self, w: usize, h: usize) -> bool {
        if (w, h) == (self.w, self.h) {
            return true;
        }
        if w < START_LEN as usize + 2 || h == 0 {
            return false;
        }
        for y in 0..self.h {
            for x in 0..self.w {
                if (x >= w || y >= h) && matches!(self.field[y][x], Tile::Snake(_)) {
                    return false;
                }
            }
        }
        let mut field = vec![vec![Tile::Free; w]; h];
        for y in 0..h.min(self.h) {
            for x in 0..w.min(self.w) {
                field[y][x] = self.field[y][x];
            }
        }
        self.field = field;
        self.w = w;
        self.h = h;
        if !self.has(Tile::Bonus) {
            self.bonus_ttl = 0;
        }
        if !self.has(Tile::Apple) && !self.spawn(Tile::Apple) {
            self.status = Status::Won;
        }
        true
    }

    fn has(&self, tile: Tile) -> bool {
        self.field.iter().flatten().any(|t| *t == tile)
    }

    fn remove(&mut self, tile: Tile) {
        for t in self.field.iter_mut().flatten() {
            if *t == tile {
                *t = Tile::Free;
            }
        }
    }

    /// Puts `tile` on a random free cell. Returns false if the board is full.
    fn spawn(&mut self, tile: Tile) -> bool {
        let free: Vec<(usize, usize)> = (0..self.h)
            .flat_map(|y| (0..self.w).map(move |x| (x, y)))
            .filter(|&(x, y)| self.field[y][x] == Tile::Free)
            .collect();
        if free.is_empty() {
            return false;
        }
        let (x, y) = free[rand::rng().random_range(0..free.len())];
        self.field[y][x] = tile;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Difficulty;

    fn rules(walls: bool) -> Rules {
        Rules {
            walls,
            difficulty: Difficulty::Normal,
            speed_up: true,
            bonus: false,
        }
    }

    fn snake_cells(g: &Game) -> usize {
        g.field
            .iter()
            .flatten()
            .filter(|t| matches!(t, Tile::Snake(_)))
            .count()
    }

    fn clear_apples(g: &mut Game) {
        g.remove(Tile::Apple);
    }

    #[test]
    fn quick_turns_cannot_reverse_into_body() {
        let mut g = Game::new(20, 10, rules(false));
        clear_apples(&mut g);
        g.input(Dir::Right);
        g.step();
        // Up then Left before the next step: Left must wait for Up to happen.
        g.input(Dir::Up);
        g.input(Dir::Left);
        g.step();
        g.step();
        assert_eq!(g.status(), Status::Running);
    }

    #[test]
    fn reversing_directly_is_ignored() {
        let mut g = Game::new(20, 10, rules(false));
        clear_apples(&mut g);
        g.input(Dir::Right);
        g.step();
        g.input(Dir::Left);
        g.step();
        assert_eq!(g.status(), Status::Running);
    }

    #[test]
    fn eating_grows_immediately() {
        let mut g = Game::new(20, 10, rules(false));
        clear_apples(&mut g);
        let (hx, hy) = g.head();
        g.field[hy][hx + 1] = Tile::Apple;
        g.input(Dir::Right);
        g.step();
        assert_eq!(g.score(), 1);
        assert_eq!(snake_cells(&g), START_LEN as usize + 1);
        assert_eq!(g.length(), START_LEN + 1);
    }

    #[test]
    fn walls_kill_and_wrap_does_not() {
        for walls in [true, false] {
            let mut g = Game::new(10, 6, rules(walls));
            clear_apples(&mut g);
            g.input(Dir::Up);
            for _ in 0..6 {
                g.step();
            }
            let expected = if walls { Status::Dead } else { Status::Running };
            assert_eq!(g.status(), expected, "walls={walls}");
        }
    }

    #[test]
    fn following_own_tail_is_safe() {
        // A length-4 snake in a 2x2 square: head (1,1), body (1,0), (0,0),
        // tail (0,1). Moving left steps into the tail's cell as it leaves.
        let mut g = Game::new(10, 6, rules(false));
        g.field = vec![vec![Tile::Free; 10]; 6];
        g.length = 4;
        g.field[1][1] = Tile::Snake(4);
        g.field[0][1] = Tile::Snake(3);
        g.field[0][0] = Tile::Snake(2);
        g.field[1][0] = Tile::Snake(1);
        g.head = (1, 1);
        g.dir = Dir::Down;
        g.status = Status::Running;
        for d in [Dir::Left, Dir::Up, Dir::Right, Dir::Down] {
            g.input(d);
            g.step();
            assert_eq!(g.status(), Status::Running);
        }
        assert_eq!(snake_cells(&g), 4);
    }

    #[test]
    fn filling_the_board_wins() {
        let mut g = Game::new(5, 1, rules(false));
        clear_apples(&mut g);
        // Snake occupies x=0..=2, head at 2. Put the apple at 3, leave 4 free.
        g.field[0][3] = Tile::Apple;
        g.input(Dir::Right);
        g.step(); // eats, new apple must go on x=4
        assert_eq!(g.tile(4, 0), Tile::Apple);
        g.step(); // eats the last free cell
        assert_eq!(g.status(), Status::Won);
    }

    #[test]
    fn resize_keeps_snake_and_refuses_to_cut_it() {
        let mut g = Game::new(20, 10, rules(false));
        assert!(g.resize(30, 15));
        assert_eq!((g.width(), g.height()), (30, 15));
        assert_eq!(snake_cells(&g), START_LEN as usize);
        assert!(!g.resize(8, 15), "head is at x=10, can't shrink to 8");
        assert!(g.has(Tile::Apple));
    }

    #[test]
    fn speed_up_gets_faster_but_not_past_floor() {
        let mut g = Game::new(20, 10, rules(false));
        let start = g.interval();
        g.apples = 30;
        assert!(g.interval() < start);
        g.apples = 10_000;
        assert_eq!(
            g.interval(),
            Duration::from_millis(Difficulty::Normal.floor_ms() as u64)
        );
    }
}
