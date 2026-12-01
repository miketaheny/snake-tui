mod app;
mod game;
mod settings;
mod ui;

use crossterm::{event, terminal};
use settings::{Difficulty, Settings, Store, MAX_H, MAX_W, MIN_H, MIN_W};
use std::io;
use std::process::exit;

const USAGE: &str = "\
snake-tui: a snake game for your terminal

Usage: snake-tui [options]

Every option can also be changed in the game (Settings). The game remembers
your last settings and your high scores.

Options:
  --fit                     Board fills the terminal (default)
  --width N                 Fixed board width in cells (turns off --fit)
  --height N                Fixed board height in cells (turns off --fit)
  --walls                   Touching an edge ends the game
  --wrap                    The snake wraps around the edges (default)
  --speed easy|normal|hard  Starting speed (default normal)
  --speedup, --no-speedup   Get faster as you eat (default on)
  --bonus, --no-bonus       Gold bonus apples worth +5 (default on)
  -h, --help                Show this help
  -V, --version             Show the version
";

fn main() {
    let mut store = Store::load();
    match parse_args(&mut store.settings) {
        Ok(true) => store.save(),
        Ok(false) => {}
        Err(msg) => {
            eprintln!("snake-tui: {msg}");
            exit(2);
        }
    }

    ui::install_panic_hook();
    let result = run(store);
    ui::restore();
    if let Err(e) = result {
        eprintln!("snake-tui: {e}");
        exit(1);
    }
}

fn run(store: Store) -> io::Result<()> {
    let mut term = ui::Term::new();
    term.init()?;
    let mut app = app::App::new(store, terminal::size()?);
    while !app.quit {
        let (w, h) = terminal::size()?;
        app.resize(w, h);
        let mut buf = ui::Buffer::new(w, h);
        app.draw(&mut buf);
        term.draw(&buf)?;
        if event::poll(app.timeout())? {
            app.handle_event(event::read()?);
        }
        app.tick();
    }
    Ok(())
}

/// Applies command-line options to the saved settings. Returns whether
/// anything changed.
fn parse_args(s: &mut Settings) -> Result<bool, String> {
    let mut args = std::env::args().skip(1);
    let mut changed = false;
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };
        let mut value = || inline.clone().or_else(|| args.next()).ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                exit(0);
            }
            "-V" | "--version" => {
                println!("snake-tui {}", env!("CARGO_PKG_VERSION"));
                exit(0);
            }
            "--fit" => s.fit = true,
            "--width" => {
                s.width = parse_dim(&value()?, MIN_W, MAX_W)?;
                s.fit = false;
            }
            "--height" => {
                s.height = parse_dim(&value()?, MIN_H, MAX_H)?;
                s.fit = false;
            }
            "--walls" => s.walls = true,
            "--wrap" => s.walls = false,
            "--speed" | "--difficulty" => {
                let v = value()?;
                s.difficulty = Difficulty::parse(&v)
                    .ok_or(format!("unknown speed '{v}' (use easy, normal or hard)"))?;
            }
            "--speedup" => s.speed_up = true,
            "--no-speedup" => s.speed_up = false,
            "--bonus" => s.bonus = true,
            "--no-bonus" => s.bonus = false,
            _ => return Err(format!("unknown option '{arg}' (see --help)")),
        }
        changed = true;
    }
    Ok(changed)
}

fn parse_dim(v: &str, min: u16, max: u16) -> Result<u16, String> {
    let n: u16 = v.parse().map_err(|_| format!("'{v}' is not a number"))?;
    if n < min || n > max {
        return Err(format!("size {n} is out of range ({min} to {max})"));
    }
    Ok(n)
}
