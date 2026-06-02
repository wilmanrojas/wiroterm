use vte::{Params, Perform};

use crate::terminal::grid::{CellFlags, Color, Grid};

pub struct Emulator {
    grid: Grid,
    version: u64,
}

impl Emulator {
    pub fn new(rows: usize, cols: usize, scrollback_limit: usize) -> Self {
        Self {
            grid: Grid::new(rows, cols, scrollback_limit),
            version: 0,
        }
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    fn touch(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    #[allow(dead_code)]
    pub fn resize(&mut self, rows: usize, cols: usize) {
        self.grid.resize(rows, cols);
        self.touch();
    }

    pub fn scroll_view_up(&mut self, step: usize) {
        let prev = self.grid.scroll_offset;
        self.grid.scroll_view_up(step);
        if self.grid.scroll_offset != prev {
            self.touch();
        }
    }

    pub fn scroll_view_down(&mut self, step: usize) {
        let prev = self.grid.scroll_offset;
        self.grid.scroll_view_down(step);
        if self.grid.scroll_offset != prev {
            self.touch();
        }
    }

    pub fn reset_scroll(&mut self) {
        if self.grid.reset_scroll() {
            self.touch();
        }
    }

    pub fn page_size(&self) -> usize {
        self.grid.rows.max(1)
    }
}

impl Perform for Emulator {
    fn print(&mut self, c: char) {
        self.touch();
        self.grid.put_char(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            0x08 => {
                self.touch();
                self.grid.backspace();
            }
            0x09 => {
                self.touch();
                self.grid.tab();
            }
            0x0a => {
                self.touch();
                self.grid.line_feed();
            }
            0x0d => {
                self.touch();
                self.grid.carriage_return();
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, _intermediates: &[u8], _ignore: bool, action: char) {
        self.touch();
        let first = params
            .iter()
            .next()
            .and_then(|p| p.first().copied())
            .unwrap_or(0);
        let nonzero = |v: u16, def: u16| if v == 0 { def } else { v };

        match action {
            'A' => {
                let n = nonzero(first, 1) as usize;
                self.grid.cursor_row = self.grid.cursor_row.saturating_sub(n);
            }
            'B' => {
                let n = nonzero(first, 1) as usize;
                self.grid.cursor_row = (self.grid.cursor_row + n)
                    .min(self.grid.rows.saturating_sub(1));
            }
            'C' => {
                let n = nonzero(first, 1) as usize;
                self.grid.cursor_col = (self.grid.cursor_col + n)
                    .min(self.grid.cols.saturating_sub(1));
            }
            'D' => {
                let n = nonzero(first, 1) as usize;
                self.grid.cursor_col = self.grid.cursor_col.saturating_sub(n);
            }
            'G' => {
                let col = nonzero(first, 1) as usize - 1;
                self.grid.cursor_col = col.min(self.grid.cols.saturating_sub(1));
            }
            'H' | 'f' => {
                let mut it = params.iter();
                let row = it
                    .next()
                    .and_then(|p| p.first().copied())
                    .map(|v| nonzero(v, 1))
                    .unwrap_or(1) as usize
                    - 1;
                let col = it
                    .next()
                    .and_then(|p| p.first().copied())
                    .map(|v| nonzero(v, 1))
                    .unwrap_or(1) as usize
                    - 1;
                self.grid.move_cursor(row, col);
            }
            'J' => self.grid.erase_display(first),
            'K' => self.grid.erase_line(first),
            'S' => self.grid.scroll_up(nonzero(first, 1) as usize),
            'm' => self.apply_sgr(params),
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, _params: &[&[u8]], _bell_terminated: bool) {}
    fn esc_dispatch(&mut self, _intermediates: &[u8], _ignore: bool, _byte: u8) {}
    fn hook(&mut self, _: &Params, _: &[u8], _: bool, _: char) {}
    fn put(&mut self, _: u8) {}
    fn unhook(&mut self) {}
}

impl Emulator {
    fn apply_sgr(&mut self, params: &Params) {
        let flat: Vec<u16> = params.iter().flat_map(|p| p.iter().copied()).collect();
        let mut i = 0;
        while i < flat.len() {
            let code = flat[i];
            i += 1;
            match code {
                0 => {
                    self.grid.current_fg = Color::Default;
                    self.grid.current_bg = Color::Default;
                    self.grid.current_flags = CellFlags::empty();
                }
                1 => self.grid.current_flags.insert(CellFlags::BOLD),
                2 => self.grid.current_flags.insert(CellFlags::DIM),
                3 => self.grid.current_flags.insert(CellFlags::ITALIC),
                4 => self.grid.current_flags.insert(CellFlags::UNDERLINE),
                7 => self.grid.current_flags.insert(CellFlags::REVERSE),
                22 => {
                    self.grid.current_flags.remove(CellFlags::BOLD);
                    self.grid.current_flags.remove(CellFlags::DIM);
                }
                23 => self.grid.current_flags.remove(CellFlags::ITALIC),
                24 => self.grid.current_flags.remove(CellFlags::UNDERLINE),
                27 => self.grid.current_flags.remove(CellFlags::REVERSE),
                30..=37 => self.grid.current_fg = Color::Indexed((code - 30) as u8),
                38 => i = parse_extended_color(&flat, i, &mut self.grid.current_fg),
                39 => self.grid.current_fg = Color::Default,
                40..=47 => self.grid.current_bg = Color::Indexed((code - 40) as u8),
                48 => i = parse_extended_color(&flat, i, &mut self.grid.current_bg),
                49 => self.grid.current_bg = Color::Default,
                90..=97 => self.grid.current_fg = Color::Indexed((code - 90 + 8) as u8),
                100..=107 => self.grid.current_bg = Color::Indexed((code - 100 + 8) as u8),
                _ => {}
            }
        }
    }
}

fn parse_extended_color(flat: &[u16], mut i: usize, target: &mut Color) -> usize {
    if i >= flat.len() {
        return i;
    }
    let kind = flat[i];
    i += 1;
    match kind {
        5 => {
            if i < flat.len() {
                *target = Color::Indexed(flat[i].min(255) as u8);
                i += 1;
            }
        }
        2 => {
            if i + 2 < flat.len() {
                let r = flat[i].min(255) as u8;
                let g = flat[i + 1].min(255) as u8;
                let b = flat[i + 2].min(255) as u8;
                *target = Color::Rgb(r, g, b);
                i += 3;
            }
        }
        _ => {}
    }
    i
}
