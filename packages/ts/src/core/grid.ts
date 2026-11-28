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

  toSvg(bgCss?: string, opts?: { fontSize?: number; title?: string }): string {
    const fontSize = Math.max(8, Math.min(28, opts?.fontSize ?? 13));
    const charW = Math.round(fontSize * 0.6 * 100) / 100;
    const lineH = Math.round(fontSize * 1.2 * 100) / 100;
    const padX = Math.round(fontSize * 0.8);
    const padY = Math.round(fontSize * 0.8);
    const width = Math.round(this.cols * charW + padX * 2);
    const height = Math.round(this.rows * lineH + padY * 2);
    const bg = normalizeSafeCssHex(bgCss);

    const out: string[] = [
      `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" shape-rendering="crispEdges">`,
    ];
    if (opts?.title) {
      out.push(`  <title>${escapeXml(opts.title)}</title>`);
    }
    out.push(`  <rect width="100%" height="100%" fill="${bg}"/>`);
    out.push(
      `  <g font-family="'IBM Plex Mono', ui-monospace, 'Noto Sans Mono CJK JP', Menlo, Consolas, monospace" font-size="${fontSize}" font-weight="500" xml:space="preserve">`,
    );

    for (let row = 0; row < this.rows; row++) {
      const base = row * this.cols;
      const y = (padY + (row + 0.82) * lineH).toFixed(1);
      let tspans = "";
      let col = 0;
      while (col < this.cols) {
        const idx = base + col;
        const sym = this.cellChar[idx] ?? " ";
        if (sym === " ") {
          col++;
          continue;
        }
        const r = this.cellR[idx];
        const g = this.cellG[idx];
        const b = this.cellB[idx];
        const startCol = col;
        let run = sym;
        let pendingSpaces = "";
        col++;
        while (col < this.cols) {
          const ni = base + col;
          const ns = this.cellChar[ni] ?? " ";
          if (ns === " ") {
            if (pendingSpaces.length >= 12) break;
            pendingSpaces += " ";
            col++;
            continue;
          }
          if (this.cellR[ni] !== r || this.cellG[ni] !== g || this.cellB[ni] !== b) break;
          if (pendingSpaces.length > 0) {
            run += pendingSpaces;
            pendingSpaces = "";
          }
          run += ns;
          col++;
        }
        const x = (padX + startCol * charW).toFixed(1);
        const fill = rgbHex(r, g, b);
        tspans += `<tspan x="${x}" fill="${fill}">${escapeXml(run)}</tspan>`;
      }
      if (tspans.length > 0) {
        out.push(`    <text y="${y}">${tspans}</text>`);
      }
    }

    out.push("  </g>");
    out.push("</svg>");
    return out.join("\n");
  }
}

function escapeXml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&apos;");
}

function rgbHex(r: number, g: number, b: number): string {
  const h = (n: number) => Math.max(0, Math.min(255, n | 0)).toString(16).padStart(2, "0");
  return `#${h(r)}${h(g)}${h(b)}`;
}

function normalizeSafeCssHex(raw?: string): string {
  if (!raw) return "#090c14";
  if (/^#[0-9a-fA-F]{6}$/.test(raw)) return raw;
  const m = /^rgb\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*\)$/.exec(raw);
  if (m) return rgbHex(Number(m[1]), Number(m[2]), Number(m[3]));
  return "#090c14";
}
