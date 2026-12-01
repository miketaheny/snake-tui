//! Off-screen drawing buffer plus a terminal that only redraws what changed.

use crossterm::{
    cursor,
    event::{DisableFocusChange, EnableFocusChange},
    execute, queue,
    style::{
        Attribute, Color, Print, ResetColor, SetAttribute, SetBackgroundColor, SetForegroundColor,
    },
    terminal::{
        disable_raw_mode, enable_raw_mode, Clear, ClearType, EnterAlternateScreen,
        LeaveAlternateScreen,
    },
};
use std::io::{self, Stdout, Write};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Style {
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
}

impl Style {
    pub const DEFAULT: Style = Style {
        fg: Color::Reset,
        bg: Color::Reset,
        bold: false,
    };

    pub fn fg(c: Color) -> Style {
        Style { fg: c, ..Style::DEFAULT }
    }

    pub fn on(self, bg: Color) -> Style {
        Style { bg, ..self }
    }

    pub fn bold(self) -> Style {
        Style { bold: true, ..self }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Cell {
    ch: char,
    style: Style,
}

const BLANK: Cell = Cell {
    ch: ' ',
    style: Style::DEFAULT,
};

pub struct BoxChars {
    tl: char,
    tr: char,
    bl: char,
    br: char,
    h: char,
    v: char,
}

pub const HEAVY: BoxChars = BoxChars { tl: '┏', tr: '┓', bl: '┗', br: '┛', h: '━', v: '┃' };
pub const DASHED: BoxChars = BoxChars { tl: '┌', tr: '┐', bl: '└', br: '┘', h: '╌', v: '╎' };
pub const ROUND: BoxChars = BoxChars { tl: '╭', tr: '╮', bl: '╰', br: '╯', h: '─', v: '│' };

#[derive(Clone)]
pub struct Buffer {
    w: u16,
    h: u16,
    cells: Vec<Cell>,
}

impl Buffer {
    pub fn new(w: u16, h: u16) -> Self {
        Self {
            w,
            h,
            cells: vec![BLANK; w as usize * h as usize],
        }
    }

    pub fn width(&self) -> u16 {
        self.w
    }

    pub fn height(&self) -> u16 {
        self.h
    }

    fn get(&self, x: u16, y: u16) -> Cell {
        self.cells[y as usize * self.w as usize + x as usize]
    }

    /// Writes one cell; anything off-screen is clipped.
    pub fn set(&mut self, x: u16, y: u16, ch: char, style: Style) {
        if x < self.w && y < self.h {
            self.cells[y as usize * self.w as usize + x as usize] = Cell { ch, style };
        }
    }

    pub fn text(&mut self, x: u16, y: u16, s: &str, style: Style) {
        for (i, ch) in s.chars().enumerate() {
            self.set(x.saturating_add(i as u16), y, ch, style);
        }
    }

    /// Centers `s` within the columns `x..x+w`.
    pub fn text_centered(&mut self, x: u16, w: u16, y: u16, s: &str, style: Style) {
        let len = s.chars().count() as u16;
        self.text(x + w.saturating_sub(len) / 2, y, s, style);
    }

    pub fn fill(&mut self, x: u16, y: u16, w: u16, h: u16, style: Style) {
        for yy in y..y.saturating_add(h) {
            for xx in x..x.saturating_add(w) {
                self.set(xx, yy, ' ', style);
            }
        }
    }

    /// Draws a box whose outer size is `w` x `h`.
    pub fn frame(&mut self, x: u16, y: u16, w: u16, h: u16, b: &BoxChars, style: Style) {
        if w < 2 || h < 2 {
            return;
        }
        let (r, btm) = (x + w - 1, y + h - 1);
        for xx in x + 1..r {
            self.set(xx, y, b.h, style);
            self.set(xx, btm, b.h, style);
        }
        for yy in y + 1..btm {
            self.set(x, yy, b.v, style);
            self.set(r, yy, b.v, style);
        }
        self.set(x, y, b.tl, style);
        self.set(r, y, b.tr, style);
        self.set(x, btm, b.bl, style);
        self.set(r, btm, b.br, style);
    }
}

/// Shortens `s` to at most `max` characters, ending with "…" if cut.
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

pub struct Term {
    out: Stdout,
    prev: Option<Buffer>,
}

impl Term {
    pub fn new() -> Self {
        Self {
            out: io::stdout(),
            prev: None,
        }
    }

    pub fn init(&mut self) -> io::Result<()> {
        enable_raw_mode()?;
        execute!(
            self.out,
            EnterAlternateScreen,
            cursor::Hide,
            EnableFocusChange,
            Clear(ClearType::All)
        )
    }

    /// Sends only the cells that changed since the last frame. A size change
    /// clears the screen and redraws everything.
    pub fn draw(&mut self, buf: &Buffer) -> io::Result<()> {
        let Term { out, prev } = self;
        let full = prev.as_ref().is_none_or(|p| p.w != buf.w || p.h != buf.h);
        if full {
            queue!(out, SetAttribute(Attribute::Reset), ResetColor, Clear(ClearType::All))?;
        }

        let mut cur: Option<Style> = None;
        let mut at: Option<(u16, u16)> = None;
        for y in 0..buf.h {
            for x in 0..buf.w {
                // Writing the bottom-right cell can scroll some terminals.
                if x == buf.w - 1 && y == buf.h - 1 {
                    continue;
                }
                let c = buf.get(x, y);
                let unchanged = match prev {
                    Some(p) if !full => p.get(x, y) == c,
                    _ => c == BLANK,
                };
                if unchanged {
                    continue;
                }
                if at != Some((x, y)) {
                    queue!(out, cursor::MoveTo(x, y))?;
                }
                let s = c.style;
                if cur.is_none_or(|p| p.bold != s.bold) {
                    let attr = if s.bold { Attribute::Bold } else { Attribute::NormalIntensity };
                    queue!(out, SetAttribute(attr))?;
                }
                if cur.is_none_or(|p| p.fg != s.fg) {
                    queue!(out, SetForegroundColor(s.fg))?;
                }
                if cur.is_none_or(|p| p.bg != s.bg) {
                    queue!(out, SetBackgroundColor(s.bg))?;
                }
                cur = Some(s);
                queue!(out, Print(c.ch))?;
                at = Some((x + 1, y));
            }
        }
        queue!(out, SetAttribute(Attribute::Reset), ResetColor)?;
        out.flush()?;
        *prev = Some(buf.clone());
        Ok(())
    }
}

/// Puts the terminal back to normal. Safe to call more than once.
pub fn restore() {
    let mut out = io::stdout();
    let _ = execute!(
        out,
        DisableFocusChange,
        SetAttribute(Attribute::Reset),
        ResetColor,
        cursor::Show,
        LeaveAlternateScreen
    );
    let _ = disable_raw_mode();
}

/// Restores the terminal before a crash message prints, so a panic never
/// leaves the shell in raw mode.
pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        default(info);
    }));
}
