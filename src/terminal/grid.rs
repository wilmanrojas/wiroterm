use std::collections::VecDeque;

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

#[derive(Clone)]
pub struct ScrollbackLine {
    pub cells: Vec<Cell>,
    pub wrapped: bool,
}

pub struct Grid {
    pub rows: usize,
    pub cols: usize,
    pub cells: Vec<Cell>,
    /// `line_wrapped[r] = true` significa que la fila r continúa en r+1 por auto-wrap.
    pub line_wrapped: Vec<bool>,
    pub scrollback: VecDeque<ScrollbackLine>,
    pub scrollback_limit: usize,
    /// Offset de scroll en líneas desde el fondo. 0 = vista live (visible normal).
    pub scroll_offset: usize,
    pub cursor_row: usize,
    pub cursor_col: usize,
    /// Wrap diferido (estilo VT/xterm): tras escribir en la última columna, el
    /// cursor se queda ahí y solo salta de línea cuando llega el próximo carácter
    /// imprimible. Evita filas en blanco espurias cuando una línea llena el ancho
    /// exacto y luego viene un salto de línea.
    pub pending_wrap: bool,
    /// Modo inserción (IRM): al escribir, desplaza el resto de la fila a la
    /// derecha en vez de sobrescribir. Lo usa zsh/readline para editar líneas.
    pub insert_mode: bool,
    pub current_fg: Color,
    pub current_bg: Color,
    pub current_flags: CellFlags,
}

impl Grid {
    pub fn new(rows: usize, cols: usize, scrollback_limit: usize) -> Self {
        Self {
            rows,
            cols,
            cells: vec![Cell::default(); rows * cols],
            line_wrapped: vec![false; rows],
            scrollback: VecDeque::new(),
            scrollback_limit,
            scroll_offset: 0,
            cursor_row: 0,
            cursor_col: 0,
            pending_wrap: false,
            insert_mode: false,
            current_fg: Color::Default,
            current_bg: Color::Default,
            current_flags: CellFlags::empty(),
        }
    }

    fn idx(&self, r: usize, c: usize) -> usize {
        r * self.cols + c
    }

    pub fn put_char(&mut self, ch: char) {
        if self.cols == 0 || self.rows == 0 {
            return;
        }
        // Wrap diferido: solo saltamos de línea al llegar el siguiente carácter,
        // no al terminar de llenar la fila anterior.
        if self.pending_wrap {
            if let Some(w) = self.line_wrapped.get_mut(self.cursor_row) {
                *w = true;
            }
            self.cursor_col = 0;
            if self.cursor_row + 1 < self.rows {
                self.cursor_row += 1;
            } else {
                self.scroll_up(1);
            }
            if let Some(w) = self.line_wrapped.get_mut(self.cursor_row) {
                *w = false;
            }
            self.pending_wrap = false;
        }
        // En modo inserción, abrir hueco desplazando el resto de la fila.
        if self.insert_mode {
            self.insert_chars(1);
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
        if self.cursor_col + 1 >= self.cols {
            // Llegamos a la última columna: dejamos el wrap pendiente.
            self.pending_wrap = true;
        } else {
            self.cursor_col += 1;
        }
    }

    pub fn line_feed(&mut self) {
        self.pending_wrap = false;
        if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        } else {
            self.scroll_up(1);
        }
    }

    pub fn carriage_return(&mut self) {
        self.pending_wrap = false;
        self.cursor_col = 0;
    }

    pub fn backspace(&mut self) {
        self.pending_wrap = false;
        if self.cursor_col > 0 {
            self.cursor_col -= 1;
        }
    }

    pub fn tab(&mut self) {
        self.pending_wrap = false;
        let next = ((self.cursor_col / 8) + 1) * 8;
        self.cursor_col = next.min(self.cols.saturating_sub(1));
    }

    /// Reverse index (RI / ESC M): sube una fila; si está arriba, desplaza el
    /// contenido hacia abajo dejando la fila superior en blanco.
    pub fn reverse_index(&mut self) {
        self.pending_wrap = false;
        if self.cursor_row > 0 {
            self.cursor_row -= 1;
            return;
        }
        for r in (1..self.rows).rev() {
            let (dst, src) = (r * self.cols, (r - 1) * self.cols);
            for c in 0..self.cols {
                self.cells[dst + c] = self.cells[src + c];
            }
            if r < self.line_wrapped.len() {
                self.line_wrapped[r] = self.line_wrapped[r - 1];
            }
        }
        for c in &mut self.cells[..self.cols] {
            *c = Cell::default();
        }
        if let Some(w) = self.line_wrapped.first_mut() {
            *w = false;
        }
    }

    pub fn scroll_up(&mut self, n: usize) {
        let n = n.min(self.rows);
        for _ in 0..n {
            // Guardar la fila superior en scrollback antes de descartarla.
            if self.scrollback_limit > 0 && self.cols > 0 {
                let top_cells: Vec<Cell> = self.cells[..self.cols].to_vec();
                let top_wrapped = self.line_wrapped.first().copied().unwrap_or(false);
                self.scrollback.push_back(ScrollbackLine {
                    cells: top_cells,
                    wrapped: top_wrapped,
                });
                while self.scrollback.len() > self.scrollback_limit {
                    self.scrollback.pop_front();
                }
            }

            for r in 0..self.rows.saturating_sub(1) {
                let src = (r + 1) * self.cols;
                let dst = r * self.cols;
                for c in 0..self.cols {
                    self.cells[dst + c] = self.cells[src + c];
                }
                self.line_wrapped[r] = self.line_wrapped[r + 1];
            }
            let last = self.rows.saturating_sub(1);
            for c in 0..self.cols {
                self.cells[last * self.cols + c] = Cell::default();
            }
            if last < self.line_wrapped.len() {
                self.line_wrapped[last] = false;
            }
        }
    }

    pub fn move_cursor(&mut self, row: usize, col: usize) {
        self.pending_wrap = false;
        self.cursor_row = row.min(self.rows.saturating_sub(1));
        self.cursor_col = col.min(self.cols.saturating_sub(1));
    }

    /// ICH: inserta `n` celdas en blanco en el cursor, empujando el resto de la
    /// fila a la derecha. Las celdas que se salen del borde se pierden.
    pub fn insert_chars(&mut self, n: usize) {
        if self.cols == 0 || self.cursor_col >= self.cols {
            return;
        }
        let n = n.min(self.cols - self.cursor_col);
        if n == 0 {
            return;
        }
        let row = self.cursor_row * self.cols;
        let start = row + self.cursor_col;
        let end = row + self.cols;
        self.cells.copy_within(start..(end - n), start + n);
        for c in &mut self.cells[start..start + n] {
            *c = Cell::default();
        }
    }

    /// DCH: borra `n` celdas en el cursor, desplazando el resto de la fila a la
    /// izquierda y rellenando el final con blancos.
    pub fn delete_chars(&mut self, n: usize) {
        if self.cols == 0 || self.cursor_col >= self.cols {
            return;
        }
        let n = n.min(self.cols - self.cursor_col);
        if n == 0 {
            return;
        }
        let row = self.cursor_row * self.cols;
        let start = row + self.cursor_col;
        let end = row + self.cols;
        self.cells.copy_within((start + n)..end, start);
        for c in &mut self.cells[(end - n)..end] {
            *c = Cell::default();
        }
    }

    pub fn erase_display(&mut self, mode: u16) {
        let cursor = self.idx(self.cursor_row, self.cursor_col);
        match mode {
            0 => {
                for c in &mut self.cells[cursor..] {
                    *c = Cell::default();
                }
                let start = self.cursor_row + 1;
                if start < self.line_wrapped.len() {
                    for w in &mut self.line_wrapped[start..] {
                        *w = false;
                    }
                }
                if self.cursor_col == 0 {
                    if let Some(w) = self.line_wrapped.get_mut(self.cursor_row) {
                        *w = false;
                    }
                }
            }
            1 => {
                let end = (cursor + 1).min(self.cells.len());
                for c in &mut self.cells[..end] {
                    *c = Cell::default();
                }
                if self.cursor_row < self.line_wrapped.len() {
                    for w in &mut self.line_wrapped[..self.cursor_row] {
                        *w = false;
                    }
                }
            }
            _ => {
                for c in &mut self.cells {
                    *c = Cell::default();
                }
                for w in &mut self.line_wrapped {
                    *w = false;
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
                if self.cursor_col == 0 {
                    if let Some(w) = self.line_wrapped.get_mut(self.cursor_row) {
                        *w = false;
                    }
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
                if let Some(w) = self.line_wrapped.get_mut(self.cursor_row) {
                    *w = false;
                }
            }
        }
    }

    pub fn resize(&mut self, rows: usize, cols: usize) {
        if rows == self.rows && cols == self.cols {
            return;
        }
        self.pending_wrap = false;
        if rows == 0 || cols == 0 {
            self.cells = Vec::new();
            self.line_wrapped = Vec::new();
            self.rows = rows;
            self.cols = cols;
            self.cursor_row = 0;
            self.cursor_col = 0;
            return;
        }

        // Preservamos el contenido visible copiando la región solapada al nuevo
        // grid. NO empujamos al scrollback: las TUIs (`vim`, `claude`) redibujan
        // todo al recibir SIGWINCH y eso duplicaría líneas. Las shells normales,
        // en cambio, solo reimprimen el prompt, así que copiar evita que el resto
        // del contenido se borre al cambiar de tamaño/panel.
        //
        // Al encoger filas anclamos al fondo (conserva el prompt y el cursor); al
        // crecer, el contenido queda arriba. En columnas conservamos la parte
        // izquierda.
        let mut new_cells = vec![Cell::default(); rows * cols];
        let mut new_wrapped = vec![false; rows];
        let copy_rows = rows.min(self.rows);
        let copy_cols = cols.min(self.cols);
        let row_src_offset = self.rows - copy_rows; // filas a saltar desde arriba al encoger

        for r in 0..copy_rows {
            let src_r = r + row_src_offset;
            for c in 0..copy_cols {
                new_cells[r * cols + c] = self.cells[src_r * self.cols + c];
            }
            new_wrapped[r] = self.line_wrapped.get(src_r).copied().unwrap_or(false);
        }

        self.cells = new_cells;
        self.line_wrapped = new_wrapped;
        self.rows = rows;
        self.cols = cols;
        self.cursor_row = self.cursor_row.saturating_sub(row_src_offset).min(rows - 1);
        self.cursor_col = self.cursor_col.min(cols - 1);
    }

    fn extract_logical_with_cursor(&self) -> (Vec<Vec<Cell>>, usize, usize) {
        let mut lines: Vec<Vec<Cell>> = Vec::new();
        let mut current: Vec<Cell> = Vec::new();

        // Líneas del scrollback (sin cursor).
        for sl in &self.scrollback {
            let take = if sl.wrapped {
                sl.cells.len()
            } else {
                trim_trailing_blanks(&sl.cells)
            };
            for c in 0..take {
                current.push(sl.cells[c]);
            }
            if !sl.wrapped {
                lines.push(std::mem::take(&mut current));
            }
        }

        // Líneas del grid visible (con cursor).
        let mut cursor_line_idx = 0;
        let mut cursor_offset = 0;
        let mut cursor_set = false;

        for r in 0..self.rows {
            let row_slice = &self.cells[r * self.cols..(r + 1) * self.cols];
            let wrapped = self.line_wrapped.get(r).copied().unwrap_or(false);
            let take = if wrapped || r == self.cursor_row {
                self.cols
            } else {
                trim_trailing_blanks(row_slice)
            };

            if r == self.cursor_row && !cursor_set {
                cursor_line_idx = lines.len();
                cursor_offset = current.len() + self.cursor_col.min(self.cols);
                cursor_set = true;
            }

            for c in 0..take {
                current.push(row_slice[c]);
            }

            if !wrapped {
                lines.push(std::mem::take(&mut current));
            }
        }

        if !current.is_empty() {
            lines.push(current);
        }

        if lines.is_empty() {
            lines.push(Vec::new());
        }

        if !cursor_set {
            cursor_line_idx = lines.len() - 1;
            cursor_offset = 0;
        }

        (lines, cursor_line_idx, cursor_offset)
    }

    pub fn scroll_view_up(&mut self, step: usize) {
        let max = self.scrollback.len();
        self.scroll_offset = (self.scroll_offset + step).min(max);
    }

    pub fn scroll_view_down(&mut self, step: usize) {
        self.scroll_offset = self.scroll_offset.saturating_sub(step);
    }

    pub fn reset_scroll(&mut self) -> bool {
        if self.scroll_offset > 0 {
            self.scroll_offset = 0;
            true
        } else {
            false
        }
    }

    pub fn snapshot(&self, version: u64) -> GridSnapshot {
        let offset = self.scroll_offset.min(self.scrollback.len());
        if offset == 0 {
            return GridSnapshot {
                version,
                rows: self.rows,
                cols: self.cols,
                cells: self.cells.clone(),
                cursor_row: self.cursor_row,
                cursor_col: self.cursor_col,
            };
        }

        // Vista scrolleada: scrollback's last `offset` arriba + visible's first (rows - offset) abajo.
        let from_scrollback = offset.min(self.rows);
        let from_visible = self.rows - from_scrollback;
        let sb_start = self.scrollback.len() - offset;

        let mut cells = vec![Cell::default(); self.rows * self.cols];
        for i in 0..from_scrollback {
            let sl = &self.scrollback[sb_start + i];
            for (c, cell) in sl.cells.iter().take(self.cols).enumerate() {
                cells[i * self.cols + c] = *cell;
            }
        }
        for i in 0..from_visible {
            for c in 0..self.cols {
                cells[(from_scrollback + i) * self.cols + c] = self.cells[i * self.cols + c];
            }
        }

        GridSnapshot {
            version,
            rows: self.rows,
            cols: self.cols,
            cells,
            // Cursor off-grid → el render lo oculta.
            cursor_row: self.rows,
            cursor_col: 0,
        }
    }
}

fn cell_is_blank(cell: &Cell) -> bool {
    cell.ch == ' '
        && matches!(cell.fg, Color::Default)
        && matches!(cell.bg, Color::Default)
        && cell.flags == CellFlags::empty()
}

fn trim_trailing_blanks(cells: &[Cell]) -> usize {
    let mut t = cells.len();
    while t > 0 && cell_is_blank(&cells[t - 1]) {
        t -= 1;
    }
    t
}

fn reflow_lines(
    lines: &[Vec<Cell>],
    new_cols: usize,
    cursor_line_idx: usize,
    cursor_offset: usize,
) -> (Vec<Vec<Cell>>, Vec<bool>, usize, usize) {
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let mut wrapped: Vec<bool> = Vec::new();
    let mut cur_row = 0;
    let mut cur_col = 0;
    let mut cursor_placed = false;

    for (li, line) in lines.iter().enumerate() {
        let is_cursor_line = li == cursor_line_idx;

        if line.is_empty() {
            rows.push(Vec::new());
            wrapped.push(false);
            if is_cursor_line && !cursor_placed {
                cur_row = rows.len() - 1;
                cur_col = 0;
                cursor_placed = true;
            }
            continue;
        }

        let chunks: Vec<&[Cell]> = line.chunks(new_cols).collect();
        let n_chunks = chunks.len();
        for (ci, chunk) in chunks.iter().enumerate() {
            rows.push(chunk.to_vec());
            wrapped.push(ci < n_chunks - 1);

            if is_cursor_line && !cursor_placed {
                let chunk_start = ci * new_cols;
                let chunk_end = chunk_start + chunk.len();
                if cursor_offset >= chunk_start && cursor_offset < chunk_end {
                    cur_row = rows.len() - 1;
                    cur_col = cursor_offset - chunk_start;
                    cursor_placed = true;
                } else if ci == n_chunks - 1 && cursor_offset >= chunk_end {
                    cur_row = rows.len() - 1;
                    cur_col = chunk.len();
                    cursor_placed = true;
                }
            }
        }
    }

    if !cursor_placed && !rows.is_empty() {
        cur_row = rows.len() - 1;
    }

    (rows, wrapped, cur_row, cur_col)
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
