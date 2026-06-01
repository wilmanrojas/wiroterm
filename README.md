# wterm

Native multi-pane terminal written in Rust. Renders on the GPU, runs a real shell per pane
with its own PTY, and emulates ANSI/VT100 through `vte`.

The layout is not free-form: it follows a fixed pattern that adapts to how many panes are
open. From the fifth pane onward a central column appears that **never subdivides**,
surrounded by top and bottom strips and side columns that do grow.

## Stack

- `winit` — cross-platform native window
- `wgpu` — GPU pipeline (Metal on macOS, Vulkan on Linux, DX12 on Windows)
- `glyphon` — monospace text on wgpu, with colored spans
- `vte` — ANSI/VT100 parser
- `portable-pty` — cross-platform PTY (ConPTY on Windows, Unix PTY on macOS/Linux)

## Status

Working:

- N shell sessions, one per pane, each with its own ANSI buffer
- Layout recomputed on every pane add
- ANSI parser with foreground in 16/256/RGB
- 5 built-in themes (Retro, Dark Slate, Solarized Dark, Dracula, Light)
- Zoom toggle, command mode for direct focus, pane numbers in the corner
- Visible cursor in the focused pane
- PTY resizes to the actual pane rect, so the shell knows its real size
- File/directory coloring that matches the theme, via `LS_COLORS` + `LSCOLORS`

Pending:

- Per-cell background color (ANSI `bg` is ignored in render)
- Bold/italic/underline (tracked in the grid but not applied visually)
- Closing panes
- Scrollback
- Mouse

## Build

You need stable Rust. For a decent experience:

```sh
cargo run --release
```

The first build takes a while — the wgpu and glyphon dependency chain is long. For day-to-day
development `cargo run` works, but typing feels slower without optimizations.

## Shortcuts

| Key | Action |
|---|---|
| `Ctrl+=` or `Ctrl++` | Add a pane + session |
| `Ctrl+Tab` | Cycle focus to the next pane |
| `Ctrl+P` + number + `Enter` | Focus pane N directly |
| `Ctrl+Shift+Z` | Toggle zoom on the focused pane |
| `Ctrl+;` | Cycle theme |
| `Esc` | Cancel command mode |
| `Ctrl+<letter>` | Send a control byte to the shell (`Ctrl+C`, `Ctrl+D`, etc.) |

## Layout

| Panes | Distribution |
|---|---|
| 1 | Fullscreen |
| 2–4 | Horizontal strips of equal height |
| 5 | Top + (left, **fixed center**, right) + bottom |
| 6 | Top splits into 2 columns |
| 7 | Bottom splits into 2 columns |
| 8 | Top into 3 columns |
| 9 | Bottom into 3 columns |
| 10+ | An 8-step cycle that subdivides top[0..2], bottom[0..2], the left and right columns. The center is never touched. |

The idea is that the central pane stays as a stable visual anchor while the satellites share
the rest of the space.

## Themes

Defined in `src/config/settings.rs`. Each theme declares:

- window background
- color for inactive panes / for the focused one
- base text color
- colors for directories, files, and executables

The last three are injected into the shell via `LS_COLORS` (GNU format, exact RGB) and
`LSCOLORS` (BSD format, 8-color palette). On macOS the default `ls` is BSD and only respects
the second one: to see the theme's RGB colors install `gls` (`brew install coreutils`) or `eza`.

Existing sessions keep the env vars they were started with. If you change theme and want
the current sessions to pick up the new colors, run `exec $SHELL` or open a new pane.

## License

MIT. See [LICENSE](LICENSE).

Copyright (c) 2026 Wilman Rojas
