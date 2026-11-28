const EDGE_CHARSET = " .'`^\",:;~-_+<>!|/\\()[]{}=*o%S8#@";

export const SCULPT_RAMP = " .'`^,:;~-+*o%S8#@";

const BAYER_4X4: ReadonlyArray<number> = [
  0, 8, 2, 10,
  12, 4, 14, 6,
  3, 11, 1, 9,
  15, 7, 13, 5,
].map((v) => v / 16 - 0.5);

export const SAMPLE_CIRCLES: ReadonlyArray<[number, number]> = [
  [0.27, 0.21],
  [0.73, 0.16],
  [0.27, 0.53],
  [0.73, 0.48],
  [0.27, 0.84],
  [0.73, 0.79],
];

const QUANT_BITS = 3;
const QUANT_LEVELS = 1 << QUANT_BITS;
const QUANT_MAX = QUANT_LEVELS - 1;
const CACHE_SIZE = 1 << (QUANT_BITS * 6);

export function sampleSculptGlyph(
  weight: number,
  col: number,
  row: number,
): string {
  const bayer = BAYER_4X4[((row & 3) << 2) | (col & 3)];
  const len = SCULPT_RAMP.length - 1;
  const idx = Math.round(weight * len + bayer * 0.65);
  if (idx <= 0) return " ";
  if (idx >= len) return SCULPT_RAMP[len];
  return SCULPT_RAMP[idx];
}

export class ShapeVectorMatcher {
  readonly chars: string;
  private readonly vectors: Float32Array;
  private readonly cache: Int16Array;

  constructor(fontFamily: string) {
    this.chars = EDGE_CHARSET;
    this.vectors = new Float32Array(EDGE_CHARSET.length * 6);
    this.cache = new Int16Array(CACHE_SIZE);
    this.cache.fill(-1);
    this.calibrate(fontFamily);
  }

  private calibrate(fontFamily: string): void {
    if (typeof document === "undefined") {
      this.fallbackCalibration();
      return;
    }
    const cellW = 24;
    const cellH = 40;
    const canvas = document.createElement("canvas");
    canvas.width = cellW;
    canvas.height = cellH;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) {
      this.fallbackCalibration();
      return;
    }

    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.font = `500 ${Math.round(cellH * 0.78)}px ${fontFamily}`;

    const radiusX = cellW * 0.27;
    const radiusY = cellH * 0.18;
    const maxDim = new Float32Array(6);

    for (let i = 0; i < this.chars.length; i++) {
      const ch = this.chars[i];
      ctx.clearRect(0, 0, cellW, cellH);
      ctx.fillStyle = "#ffffff";
      ctx.fillText(ch, cellW * 0.5, cellH * 0.53);
      const data = ctx.getImageData(0, 0, cellW, cellH).data;

      const base = i * 6;
      for (let d = 0; d < 6; d++) {
        const cx = SAMPLE_CIRCLES[d][0] * cellW;
        const cy = SAMPLE_CIRCLES[d][1] * cellH;
        const x0 = Math.max(0, Math.floor(cx - radiusX));
        const x1 = Math.min(cellW - 1, Math.ceil(cx + radiusX));
        const y0 = Math.max(0, Math.floor(cy - radiusY));
        const y1 = Math.min(cellH - 1, Math.ceil(cy + radiusY));

        let sum = 0;
        let count = 0;
        for (let y = y0; y <= y1; y++) {
          const dy = (y + 0.5 - cy) / radiusY;
          const dy2 = dy * dy;
          for (let x = x0; x <= x1; x++) {
            const dx = (x + 0.5 - cx) / radiusX;
            if (dx * dx + dy2 <= 1.0) {
              sum += data[(y * cellW + x) * 4 + 3] / 255;
              count++;
            }
          }
        }
        const val = count > 0 ? sum / count : 0;
        this.vectors[base + d] = val;
        if (val > maxDim[d]) maxDim[d] = val;
      }
    }

    for (let i = 0; i < this.chars.length; i++) {
      const base = i * 6;
      for (let d = 0; d < 6; d++) {
        const m = maxDim[d];
        if (m > 1e-4) this.vectors[base + d] /= m;
      }
    }
  }

  private fallbackCalibration(): void {
    for (let i = 0; i < this.chars.length; i++) {
      const density = i / (this.chars.length - 1);
      const base = i * 6;
      for (let d = 0; d < 6; d++) this.vectors[base + d] = density;
    }
  }

  match(
    v0: number,
    v1: number,
    v2: number,
    v3: number,
    v4: number,
    v5: number,
    contrast: number,
  ): string {
    const maxV = Math.max(v0, v1, v2, v3, v4, v5);
    if (maxV < 0.04) return " ";

    let e0 = v0;
    let e1 = v1;
    let e2 = v2;
    let e3 = v3;
    let e4 = v4;
    let e5 = v5;
    if (contrast > 1.01 && maxV > 1e-4) {
      const invMax = 1 / maxV;
      e0 = maxV * (v0 * invMax) ** contrast;
      e1 = maxV * (v1 * invMax) ** contrast;
      e2 = maxV * (v2 * invMax) ** contrast;
      e3 = maxV * (v3 * invMax) ** contrast;
      e4 = maxV * (v4 * invMax) ** contrast;
      e5 = maxV * (v5 * invMax) ** contrast;
    }

    const q0 = Math.min(QUANT_MAX, (e0 * QUANT_MAX + 0.5) | 0);
    const q1 = Math.min(QUANT_MAX, (e1 * QUANT_MAX + 0.5) | 0);
    const q2 = Math.min(QUANT_MAX, (e2 * QUANT_MAX + 0.5) | 0);
    const q3 = Math.min(QUANT_MAX, (e3 * QUANT_MAX + 0.5) | 0);
    const q4 = Math.min(QUANT_MAX, (e4 * QUANT_MAX + 0.5) | 0);
    const q5 = Math.min(QUANT_MAX, (e5 * QUANT_MAX + 0.5) | 0);

    const key =
      q0 | (q1 << 3) | (q2 << 6) | (q3 << 9) | (q4 << 12) | (q5 << 15);
    let bestIdx = this.cache[key];
    if (bestIdx === -1) {
      const t0 = q0 / QUANT_MAX;
      const t1 = q1 / QUANT_MAX;
      const t2 = q2 / QUANT_MAX;
      const t3 = q3 / QUANT_MAX;
      const t4 = q4 / QUANT_MAX;
      const t5 = q5 / QUANT_MAX;

      bestIdx = 0;
      let bestDist = Infinity;
      const n = this.chars.length;
      const vec = this.vectors;
      for (let i = 0; i < n; i++) {
        const b = i * 6;
        const d0 = vec[b] - t0;
        const d1 = vec[b + 1] - t1;
        const d2 = vec[b + 2] - t2;
        const d3 = vec[b + 3] - t3;
        const d4 = vec[b + 4] - t4;
        const d5 = vec[b + 5] - t5;
        const dist = d0 * d0 + d1 * d1 + d2 * d2 + d3 * d3 + d4 * d4 + d5 * d5;
        if (dist < bestDist) {
          bestDist = dist;
          bestIdx = i;
        }
      }
      this.cache[key] = bestIdx;
    }
    return this.chars[bestIdx];
  }
}
