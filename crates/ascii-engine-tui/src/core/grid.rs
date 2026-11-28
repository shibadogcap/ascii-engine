use crate::core::math::Rgb;

#[derive(Clone, Copy)]
pub struct Cell {
    pub ch: char,
    pub fg: Rgb,
    pub depth: f64,
}

#[derive(Clone)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
}

impl Grid {
    pub fn new(cols: usize, rows: usize) -> Self {
        Grid {
            cols,
            rows,
            cells: vec![
                Cell {
                    ch: ' ',
                    fg: (0, 0, 0),
                    depth: f64::INFINITY,
                };
                cols * rows
            ],
        }
    }

    pub fn clear(&mut self) {
        for c in &mut self.cells {
            c.ch = ' ';
            c.fg = (0, 0, 0);
            c.depth = f64::INFINITY;
        }
    }

    pub fn write(&mut self, col: i64, row: i64, ch: char, fg: Rgb, depth: f64) {
        if col < 0 || row < 0 || col as usize >= self.cols || row as usize >= self.rows {
            return;
        }
        let i = row as usize * self.cols + col as usize;
        let c = &mut self.cells[i];
        if depth <= c.depth {
            c.ch = ch;
            c.fg = fg;
            c.depth = depth;
        }
    }

    pub fn to_plain_text(&self) -> String {
        let mut out = String::new();
        plain_frame(self, &mut out);
        out
    }
}

pub fn diff_frame(grid: &Grid, prev: &Grid, out: &mut String) {
    for row in 0..grid.rows {
        let mut first: Option<usize> = None;
        let mut last = 0usize;
        for col in 0..grid.cols {
            let i = row * grid.cols + col;
            let a = grid.cells[i];
            let b = prev.cells[i];
            if a.ch != b.ch || a.fg != b.fg {
                if first.is_none() {
                    first = Some(col);
                }
                last = col;
            }
        }
        let Some(start) = first else { continue };
        out.push_str(&format!("\x1b[{};{}H", row + 1, start + 1));
        let mut cur: Option<Rgb> = None;
        for col in start..=last {
            let a = grid.cells[row * grid.cols + col];
            if cur != Some(a.fg) {
                out.push_str(&format!("\x1b[38;2;{};{};{}m", a.fg.0, a.fg.1, a.fg.2));
                cur = Some(a.fg);
            }
            out.push(a.ch);
        }
    }
}

pub fn full_frame(grid: &Grid, out: &mut String, bg: Rgb) {
    out.push_str(&format!("\x1b[48;2;{};{};{}m\x1b[2J", bg.0, bg.1, bg.2));
    let mut cur: Option<Rgb> = None;
    for row in 0..grid.rows {
        out.push_str(&format!("\x1b[{};1H", row + 1));
        for col in 0..grid.cols {
            let a = grid.cells[row * grid.cols + col];
            if cur != Some(a.fg) {
                out.push_str(&format!("\x1b[38;2;{};{};{}m", a.fg.0, a.fg.1, a.fg.2));
                cur = Some(a.fg);
            }
            out.push(a.ch);
        }
    }
}

pub fn plain_frame(grid: &Grid, out: &mut String) {
    for row in 0..grid.rows {
        for col in 0..grid.cols {
            out.push(grid.cells[row * grid.cols + col].ch);
        }
        out.push('\n');
    }
}
