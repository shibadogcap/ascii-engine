export type CellWriter = (
  col: number,
  row: number,
  ch: string,
  r: number,
  g: number,
  b: number,
  depth: number,
) => void;

export interface ViewportMetrics {
  cols: number;
  rows: number;
  cssW: number;
  cssH: number;
  cellW: number;
  cellH: number;
  offsetX: number;
  offsetY: number;
}

export class CellGrid {
  cols = 0;
  rows = 0;
  cellChar: string[] = [];
  cellR = new Uint8Array(0);
  cellG = new Uint8Array(0);
  cellB = new Uint8Array(0);
  cellDepth = new Float32Array(0);

  resize(cols: number, rows: number): void {
    this.cols = cols;
    this.rows = rows;
    const total = cols * rows;
    if (this.cellChar.length !== total) {
      this.cellChar = new Array<string>(total).fill(" ");
      this.cellR = new Uint8Array(total);
      this.cellG = new Uint8Array(total);
      this.cellB = new Uint8Array(total);
      this.cellDepth = new Float32Array(total);
    }
  }

  clear(): void {
    this.cellChar.fill(" ");
    this.cellDepth.fill(999);
  }

  readonly write: CellWriter = (col, row, ch, r, g, b, depth) => {
    if (col < 0 || col >= this.cols || row < 0 || row >= this.rows) return;
    const idx = row * this.cols + col;
    if (depth <= this.cellDepth[idx]) {
      this.cellChar[idx] = ch;
      this.cellR[idx] = r;
      this.cellG[idx] = g;
      this.cellB[idx] = b;
      this.cellDepth[idx] = depth;
    }
  };

  toAsciiText(): string {
    const lines: string[] = new Array(this.rows);
    for (let r = 0; r < this.rows; r++) {
      let line = "";
      const base = r * this.cols;
      for (let c = 0; c < this.cols; c++) {
        line += this.cellChar[base + c] ?? " ";
      }
      lines[r] = line;
    }
    return lines.join("\n");
  }

  toAnsiText(bgCss?: string): string {
    const lines: string[] = new Array(this.rows);
    let prefix = "";
    if (bgCss && bgCss.startsWith("#") && bgCss.length === 7) {
      const r = parseInt(bgCss.slice(1, 3), 16);
      const g = parseInt(bgCss.slice(3, 5), 16);
      const b = parseInt(bgCss.slice(5, 7), 16);
      prefix = `\x1b[48;2;${r};${g};${b}m`;
    }
    for (let row = 0; row < this.rows; row++) {
      let line = prefix;
      let lastKey = -1;
      const base = row * this.cols;
      for (let col = 0; col < this.cols; col++) {
        const idx = base + col;
        const ch = this.cellChar[idx] ?? " ";
        if (ch === " ") {
          line += " ";
          continue;
        }
        const r = this.cellR[idx];
        const g = this.cellG[idx];
        const b = this.cellB[idx];
        const key = (r << 16) | (g << 8) | b;
        if (key !== lastKey) {
          line += `\x1b[38;2;${r};${g};${b}m`;
          lastKey = key;
        }
        line += ch;
      }
      lines[row] = `${line}\x1b[0m`;
    }
    return lines.join("\n");
  }
}
