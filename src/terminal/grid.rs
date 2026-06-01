#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

impl Color {
    pub fn to_rgb(self, is_fg: bool) -> (u8, u8, u8) {
        match self {
            Color::Default => {
                if is_fg {
                    (220, 226, 236)
                } else {
                    (16, 20, 30)
                }
            }
            Color::Indexed(i) => indexed_to_rgb(i),
            Color::Rgb(r, g, b) => (r, g, b),
        }
    }
}

fn indexed_to_rgb(i: u8) -> (u8, u8, u8) {
    const BASIC: [(u8, u8, u8); 16] = [
        (0, 0, 0),
        (205, 49, 49),
        (13, 188, 121),
        (229, 229, 16),
        (36, 114, 200),
        (188, 63, 188),
        (17, 168, 205),
        (229, 229, 229),
        (102, 102, 102),
        (241, 76, 76),
        (35, 209, 139),
        (245, 245, 67),
        (59, 142, 234),
        (214, 112, 214),
        (41, 184, 219),
        (255, 255, 255),
    ];
    if (i as usize) < 16 {
        return BASIC[i as usize];
    }
    if i < 232 {
        let n = i - 16;
        let r = n / 36;
        let g = (n % 36) / 6;
        let b = n % 6;
        let scale = |c: u8| -> u8 {
            if c == 0 {
                0
            } else {
                55 + c * 40
            }
        };
        return (scale(r), scale(g), scale(b));
    }
    let lv = (8u16 + (i as u16 - 232) * 10).min(255) as u8;
    (lv, lv, lv)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CellFlags(pub u8);

impl CellFlags {
    pub const BOLD: Self = Self(0b00001);
    pub const ITALIC: Self = Self(0b00010);
    pub const UNDERLINE: Self = Self(0b00100);
    pub const REVERSE: Self = Self(0b01000);
    pub const DIM: Self = Self(0b10000);

    pub const fn empty() -> Self {
        Self(0)
    }
    pub fn contains(&self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }
    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    pub flags: CellFlags,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: Color::Default,
            bg: Color::Default,
            flags: CellFlags::empty(),
        }
    }
}

pub struct Grid {
    pub rows: usize,
    pub cols: usize,
    pub cells: Vec<Cell>,
    pub cursor_row: usize,
    pub cursor_col: usize,
    pub current_fg: Color,
    pub current_bg: Color,
    pub current_flags: CellFlags,
}

impl Grid {
    pub fn new(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            cells: vec![Cell::default(); rows * cols],
            cursor_row: 0,
            cursor_col: 0,
            current_fg: Color::Default,
            current_bg: Color::Default,
            current_flags: CellFlags::empty(),
        }
    }

    fn idx(&self, r: usize, c: usize) -> usize {
        r * self.cols + c
    }

    pub fn put_char(&mut self, ch: char) {
        if self.cursor_col >= self.cols {
            self.newline();
        }
        let r = self.cursor_row.min(self.rows.saturating_sub(1));
        let c = self.cursor_col;
        let i = self.idx(r, c);
        let fg = self.current_fg;
        let bg = self.current_bg;
        let flags = self.current_flags;
        let cell = &mut self.cells[i];
        cell.ch = ch;
        cell.fg = fg;
        cell.bg = bg;
        cell.flags = flags;
        self.cursor_col += 1;
    }

    pub fn newline(&mut self) {
        self.cursor_col = 0;
        if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        } else {
            self.scroll_up(1);
        }
    }

    pub fn line_feed(&mut self) {
        if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        } else {
            self.scroll_up(1);
        }
    }

    pub fn carriage_return(&mut self) {
        self.cursor_col = 0;
    }

    pub fn backspace(&mut self) {
        if self.cursor_col > 0 {
            self.cursor_col -= 1;
        }
    }

    pub fn tab(&mut self) {
        let next = ((self.cursor_col / 8) + 1) * 8;
        self.cursor_col = next.min(self.cols.saturating_sub(1));
    }

    pub fn scroll_up(&mut self, n: usize) {
        let n = n.min(self.rows);
        for _ in 0..n {
            for r in 0..self.rows.saturating_sub(1) {
                let src = (r + 1) * self.cols;
                let dst = r * self.cols;
                for c in 0..self.cols {
                    self.cells[dst + c] = self.cells[src + c];
                }
            }
            let last = self.rows.saturating_sub(1) * self.cols;
            for c in 0..self.cols {
                self.cells[last + c] = Cell::default();
            }
        }
    }

    pub fn move_cursor(&mut self, row: usize, col: usize) {
        self.cursor_row = row.min(self.rows.saturating_sub(1));
        self.cursor_col = col.min(self.cols.saturating_sub(1));
    }

    pub fn erase_display(&mut self, mode: u16) {
        let cursor = self.idx(self.cursor_row, self.cursor_col);
        match mode {
            0 => {
                for c in &mut self.cells[cursor..] {
                    *c = Cell::default();
                }
            }
            1 => {
                let end = (cursor + 1).min(self.cells.len());
                for c in &mut self.cells[..end] {
                    *c = Cell::default();
                }
            }
            _ => {
                for c in &mut self.cells {
                    *c = Cell::default();
                }
            }
        }
    }

    pub fn erase_line(&mut self, mode: u16) {
        let row_start = self.cursor_row * self.cols;
        let row_end = row_start + self.cols;
        let cursor = row_start + self.cursor_col;
        match mode {
            0 => {
                for c in &mut self.cells[cursor..row_end] {
                    *c = Cell::default();
                }
            }
            1 => {
                let end = (cursor + 1).min(row_end);
                for c in &mut self.cells[row_start..end] {
                    *c = Cell::default();
                }
            }
            _ => {
                for c in &mut self.cells[row_start..row_end] {
                    *c = Cell::default();
                }
            }
        }
    }

    pub fn resize(&mut self, rows: usize, cols: usize) {
        if rows == self.rows && cols == self.cols {
            return;
        }
        let mut new_cells = vec![Cell::default(); rows * cols];
        let r_copy = rows.min(self.rows);
        let c_copy = cols.min(self.cols);
        for r in 0..r_copy {
            for c in 0..c_copy {
                new_cells[r * cols + c] = self.cells[r * self.cols + c];
            }
        }
        self.cells = new_cells;
        self.rows = rows;
        self.cols = cols;
        self.cursor_row = self.cursor_row.min(rows.saturating_sub(1));
        self.cursor_col = self.cursor_col.min(cols.saturating_sub(1));
    }

    pub fn snapshot(&self, version: u64) -> GridSnapshot {
        GridSnapshot {
            version,
            rows: self.rows,
            cols: self.cols,
            cells: self.cells.clone(),
            cursor_row: self.cursor_row,
            cursor_col: self.cursor_col,
        }
    }
}

#[derive(Clone)]
pub struct GridSnapshot {
    pub version: u64,
    pub rows: usize,
    pub cols: usize,
    pub cells: Vec<Cell>,
    #[allow(dead_code)]
    pub cursor_row: usize,
    #[allow(dead_code)]
    pub cursor_col: usize,
}
