# snake-tui

A Snake game for your terminal, written in Rust. The board fills your terminal, every option can be changed in the game, and your settings and high scores are saved between runs.

This is a fork of [RiccardoSegala04/snake-tui](https://github.com/RiccardoSegala04/snake-tui) that adds pause, in-game settings, saved high scores, live resizing and a set of gameplay fixes. The `snake-tui` crate on crates.io is the original version, not this fork.

## Features

- **Fills the terminal**: the board takes the whole window and resizes with it mid-game
- **Pause**: `P` (or `Space`/`Esc`), plus automatic pause when the terminal loses focus
- **In-game settings**: board size, wrap or deadly walls, speed, speed-up, bonus apples
- **Saved progress**: settings, last game and top 10 high scores persist between runs
- **Controls on screen**: every screen shows its keys, and `?` opens the full list
- **Steady speed and safe turns**: key presses don't speed the snake up, and quick turns are queued so you can't reverse into yourself
- **Cross-platform**: built on [crossterm](https://crates.io/crates/crossterm), so it runs on macOS, Linux and Windows

## Contents

- [Installation](#installation)
- [Usage](#usage)
- [Development](#development)
- [License](#license)

## Installation

You need a Rust toolchain ([rustup](https://rustup.rs)). Install straight from GitHub:

```bash
cargo install --git https://github.com/miketaheny/snake-tui
```

Or from a local clone:

```bash
git clone https://github.com/miketaheny/snake-tui.git
cd snake-tui
cargo install --path .
```

Either way the `snake-tui` binary goes into `~/.cargo/bin`, which rustup adds to your `PATH`.
If you previously installed the original crate (`cargo install snake-tui`), this replaces it.

## Usage

Start the game with:

```bash
snake-tui
```

Eat red apples (+1) to grow. Gold bonus apples (+5) show up now and then and vanish after a few seconds.
The game ends when the snake runs into itself, or into an edge when walls are on.

By default the board fills the whole terminal. Resize the window mid-game and the board resizes with it.
If you shrink the window so far that the snake would be cut off, the game pauses until you make it bigger again.

### Controls

| Key | Action |
| --- | --- |
| `←↑↓→`, `WASD`, `HJKL` | Move (any direction starts a game) |
| `P` or `Space` | Pause / resume |
| `Esc` | Pause in game, back in menus |
| `R` | Restart (paused or game over) |
| `S` | Settings (paused or game over) |
| `H` | High scores (paused or game over) |
| `M` | Main menu (paused or game over) |
| `?` | Controls screen |
| `Q` or `Ctrl+C` | Quit |

The game also pauses itself when the terminal loses focus.

### Settings

Everything can be changed in the game under **Settings**:

- **Board size**: fit the terminal, or a custom width and height
- **Edges**: wrap around, or deadly walls
- **Speed**: Easy, Normal or Hard
- **Speed up as you eat**: on or off
- **Gold bonus apples**: on or off
- **Reset high scores**

Settings, the last game's score and the top 10 high scores are saved automatically, and the best score is tracked separately for each speed and edge mode.
They are stored in `~/Library/Application Support/snake-tui/state.txt` on macOS, `~/.config/snake-tui/state.txt` on Linux
(or `$XDG_CONFIG_HOME/snake-tui/state.txt`), and `%APPDATA%\snake-tui\state.txt` on Windows.

The same options can be passed on the command line, for example `snake-tui --walls --speed hard`. Run `snake-tui --help` for the full list.

## Development

```bash
cargo run            # play a debug build
cargo test           # game logic and save-file tests
cargo build --release
```

The code is split into:

- `src/game.rs`: game rules (movement, growth, collisions, resizing), with no terminal code
- `src/settings.rs`: settings and high scores, plus the save file
- `src/ui.rs`: off-screen buffer and a renderer that only redraws changed cells
- `src/app.rs`: screens, key handling and drawing
- `src/main.rs`: command-line options and the main loop

## License

MIT, as declared in `Cargo.toml`. Original game by Riccardo Segala.
