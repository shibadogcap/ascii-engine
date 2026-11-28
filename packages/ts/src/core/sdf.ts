import type { CellWriter, ViewportMetrics } from "./grid";
import { clamp, type RGB } from "./math";
import { sampleSculptGlyph, SAMPLE_CIRCLES, ShapeVectorMatcher } from "./shapeVectors";
import type { SceneLighting } from "./scene";

export const CAM_PITCH_RAD = 0.31;
export const CAM_COS_P = Math.cos(CAM_PITCH_RAD);
export const CAM_SIN_P = Math.sin(CAM_PITCH_RAD);

export function smin(a: number, b: number, k: number): number {
  const h = Math.max(k - Math.abs(a - b), 0) / k;
  return Math.min(a, b) - h * h * k * 0.25;
}

export function sdRoundCone(
  px: number,
  py: number,
  pz: number,
  ax: number,
  ay: number,
  az: number,
  bx: number,
  by: number,
  bz: number,
  ra: number,
  rb: number,
): number {
  const bax = bx - ax;
  const bay = by - ay;
  const baz = bz - az;
  const pax = px - ax;
  const pay = py - ay;
  const paz = pz - az;
  const l2 = bax * bax + bay * bay + baz * baz;
  let h = l2 > 1e-6 ? (pax * bax + pay * bay + paz * baz) / l2 : 0;
  if (h < 0) h = 0;
  else if (h > 1) h = 1;
  const dx = pax - bax * h;
  const dy = pay - bay * h;
  const dz = paz - baz * h;
  return Math.sqrt(dx * dx + dy * dy + dz * dz) - (ra + (rb - ra) * h);
}

export function sdCapsule(
  px: number,
  py: number,
  pz: number,
  ax: number,
  ay: number,
  az: number,
  bx: number,
  by: number,
  bz: number,
  r: number,
): number {
  return sdRoundCone(px, py, pz, ax, ay, az, bx, by, bz, r, r);
}

export function sdSphere(
  px: number,
  py: number,
  pz: number,
  cx: number,
  cy: number,
  cz: number,
  r: number,
): number {
  return Math.hypot(px - cx, py - cy, pz - cz) - r;
}

export function sdEllipsoid(
  px: number,
  py: number,
  pz: number,
  cx: number,
  cy: number,
  cz: number,
  rx: number,
  ry: number,
  rz: number,
): number {
  const dx = px - cx;
  const dy = py - cy;
  const dz = pz - cz;
  const qx = dx / rx;
  const qy = dy / ry;
  const qz = dz / rz;
  const k0 = Math.sqrt(qx * qx + qy * qy + qz * qz);
  if (k0 < 1e-6) return -Math.min(rx, ry, rz);
  const wx = qx / rx;
  const wy = qy / ry;
  const wz = qz / rz;
  const k1 = Math.sqrt(wx * wx + wy * wy + wz * wz);
  return (k0 * (k0 - 1)) / k1;
}

export interface RayHit {
  hit: boolean;
  lx: number;
  ly: number;
  lz: number;
  nx: number;
  ny: number;
  nz: number;
  mat: number;
  depth: number;
  minDist: number;
}

export function createRayHit(): RayHit {
  return {
    hit: false,
    lx: 0,
    ly: 0,
    lz: 0,
    nx: 0,
    ny: 0,
    nz: 1,
    mat: 0,
    depth: 999,
    minDist: 999,
  };
}

export interface SdfShadeResult {
  weight: number;
  r: number;
  g: number;
  b: number;
}

export interface SdfVolume {
  readonly cosYaw: number;
  readonly sinYaw: number;
  readonly boundScreenX: number;
  readonly boundScreenY: number;
  readonly boundR: number;
  evalDistance(lx: number, ly: number, lz: number): number;
  classifyMaterial(lx: number, ly: number, lz: number): number;
  shadeMaterial(
    mat: number,
    hit: RayHit,
    lighting: SceneLighting,
    isShadedMono: boolean,
  ): SdfShadeResult;
}

export interface SculptLightingResult {
  diff: number;
  fresnel: number;
  rim: number;
  ao: number;
  lit: number;
}

export function computeSculptLighting(
  hit: RayHit,
  lighting: SceneLighting,
): SculptLightingResult {
  const ld = lighting.lightDir;
  const ndl = hit.nx * ld[0] + hit.ny * ld[1] + hit.nz * ld[2];
  const diff = Math.max(0, Math.min(1, ndl * 0.56 + 0.44));
  const fresnel = Math.pow(1 - Math.max(0, hit.nz), 2.1);
  const rim = fresnel * (hit.ny * 0.45 + 0.55);
  const ao = 0.74 + 0.26 * Math.min(1, hit.ly / 0.55);
  const lit = Math.min(
    1,
    diff * ao * 0.92 + rim * (0.28 + lighting.rimStrength * 0.35),
  );
  return { diff, fresnel, rim, ao, lit };
}

export function finalizeShadedColor(
  baseColor: RGB,
  tonalBias: number,
  sculpt: SculptLightingResult,
  isPrimary: boolean,
  lighting: SceneLighting,
  isShadedMono: boolean,
): SdfShadeResult {
  const isDark = lighting.isDark;
  const rawWeight = isDark
    ? 0.26 + sculpt.lit * 0.68 + tonalBias
    : 0.94 - sculpt.lit * 0.42 + sculpt.fresnel * 0.14 + tonalBias;
  const weight = Math.max(0.2, Math.min(0.96, rawWeight));

  if (isShadedMono) {
    return {
      weight,
      r: lighting.monoInk.r,
      g: lighting.monoInk.g,
      b: lighting.monoInk.b,
    };
  }

  const shadeGain = isPrimary ? 1 : 0.84 + sculpt.lit * 0.24;
  const rimMix = Math.min(0.55, sculpt.rim * lighting.rimStrength);
  const rBase = Math.min(255, baseColor.r * shadeGain);
  const gBase = Math.min(255, baseColor.g * shadeGain);
  const bBase = Math.min(255, baseColor.b * shadeGain);
  return {
    weight,
    r: Math.min(255, Math.round(rBase + (lighting.rimColor.r - rBase) * rimMix)),
    g: Math.min(255, Math.round(gBase + (lighting.rimColor.g - gBase) * rimMix)),
    b: Math.min(255, Math.round(bBase + (lighting.rimColor.b - bBase) * rimMix)),
  };
}

export function traceSdfRay(
  vol: SdfVolume,
  wx: number,
  wy: number,
  computeShading: boolean,
  out: RayHit,
): boolean {
  const bdx = wx - vol.boundScreenX;
  const bdy = wy - vol.boundScreenY;
  const r2 = vol.boundR * vol.boundR;
  const d2 = bdx * bdx + bdy * bdy;
  if (d2 > r2) {
    out.hit = false;
    out.depth = 999;
    out.minDist = Math.sqrt(d2) - vol.boundR + 0.2;
    return false;
  }

  const zHalf = Math.sqrt(r2 - d2);
  const cy = vol.cosYaw;
  const sy = vol.sinYaw;
  let wz = zHalf + 0.04;
  const wzMin = -zHalf - 0.04;
  let minDist = 1e6;

  for (let step = 0; step < 16; step++) {
    const ry = wy * CAM_COS_P + wz * CAM_SIN_P;
    const rz = -wy * CAM_SIN_P + wz * CAM_COS_P;
    const lx = wx * cy + rz * sy;
    const lz = -wx * sy + rz * cy;

    const dist = vol.evalDistance(lx, ry, lz);
    if (dist < minDist) minDist = dist;

    if (dist < 0.007) {
      out.hit = true;
      out.lx = lx;
      out.ly = ry;
      out.lz = lz;
      out.depth = 1.2 - wz;
      out.minDist = 0;

      if (!computeShading) {
        out.nx = 0;
        out.ny = 0;
        out.nz = 1;
        out.mat = 0;
        return true;
      }

      const e = 0.0065;
      const d1 = vol.evalDistance(lx + e, ry - e, lz - e);
      const d2s = vol.evalDistance(lx - e, ry - e, lz + e);
      const d3 = vol.evalDistance(lx - e, ry + e, lz - e);
      const d4 = vol.evalDistance(lx + e, ry + e, lz + e);

      const nlx = d1 - d2s - d3 + d4;
      const nly = -d1 - d2s + d3 + d4;
      const nlz = -d1 + d2s - d3 + d4;
      const invLen = 1 / (Math.hypot(nlx, nly, nlz) || 1);
      const ulx = nlx * invLen;
      const uly = nly * invLen;
      const ulz = nlz * invLen;

      const wnx = ulx * cy - ulz * sy;
      const wny = uly;
      const wnz = ulx * sy + ulz * cy;
      out.nx = wnx;
      out.ny = wny * CAM_COS_P - wnz * CAM_SIN_P;
      out.nz = wny * CAM_SIN_P + wnz * CAM_COS_P;
      out.mat = vol.classifyMaterial(lx, ry, lz);
      return true;
    }

    wz -= Math.max(dist, 0.014);
    if (wz < wzMin) break;
  }

  out.hit = false;
  out.depth = 999;
  out.minDist = minDist;
  return false;
}

export interface RenderSdfActorParams {
  volume: SdfVolume;
  style: "silhouette" | "shaded" | "full";
  worldX: number;
  groundY: number;
  jumpOffset: number;
  altitudeY?: number;
  screenLiftPx?: number;
  scalePx: number;
  heading: number;
  laneDepthOffset: number;
  lighting: SceneLighting;
  viewport: ViewportMetrics;
  matcher: ShapeVectorMatcher;
  contrast: number;
  writeCell: CellWriter;
  shadow?: {
    enabled?: boolean;
    rxMin?: number;
    rxHeadingSpan?: number;
    ryMin?: number;
    ryHeadingSpan?: number;
  };
  boundsPad?: {
    x?: number;
    top?: number;
    bottom?: number;
  };
}

export function renderSdfActorToGrid(params: RenderSdfActorParams): void {
  const {
    volume,
    style,
    worldX,
    groundY,
    jumpOffset,
    scalePx,
    heading,
    laneDepthOffset,
    lighting,
    viewport,
    matcher,
    contrast,
    writeCell,
  } = params;
  const altitudeY = params.altitudeY ?? 0;
  const screenLiftPx = params.screenLiftPx ?? 0;
  const { cols, rows, cellW, cellH, offsetX, offsetY } = viewport;
  const invScale = 1 / Math.max(1, scalePx);
  const bodyBaseY = groundY - (jumpOffset + altitudeY) * scalePx * 0.4 - screenLiftPx;

  const isShadedMono = style === "shaded";
  const isSilhouette = style === "silhouette";

  if (!isSilhouette && (params.shadow?.enabled ?? true)) {
    const sh = lighting.shadow;
    const elev = jumpOffset + altitudeY + screenLiftPx / Math.max(1, scalePx * 0.45);
    const airShrink = Math.max(0.22, 1 - elev * 0.38);
    const shadowFade = Math.max(0.25, 1 - elev * 0.28);
    const ch = Math.abs(Math.cos(heading));
    const rxMin = params.shadow?.rxMin ?? 0.24;
    const rxSpan = params.shadow?.rxHeadingSpan ?? 0.24;
    const ryMin = params.shadow?.ryMin ?? 0.09;
    const rySpan = params.shadow?.ryHeadingSpan ?? 0.08;
    const shadowRx = scalePx * (rxMin + rxSpan * ch) * airShrink;
    const shadowRy = scalePx * (ryMin + rySpan * (1 - ch)) * airShrink;

    const minC = Math.max(0, Math.floor((worldX - shadowRx - offsetX) / cellW));
    const maxC = Math.min(cols - 1, Math.ceil((worldX + shadowRx - offsetX) / cellW));
    const minR = Math.max(0, Math.floor((groundY - shadowRy - offsetY) / cellH));
    const maxR = Math.min(rows - 1, Math.ceil((groundY + shadowRy - offsetY) / cellH));

    for (let row = minR; row <= maxR; row++) {
      const py = offsetY + (row + 0.5) * cellH;
      const ny = (py - groundY) / Math.max(1, shadowRy);
      for (let col = minC; col <= maxC; col++) {
        const px = offsetX + (col + 0.5) * cellW;
        const nx = (px - worldX) / Math.max(1, shadowRx);
        const d2 = nx * nx + ny * ny;
        if (d2 < 1) {
          const dens = (1 - d2) * (lighting.isDark ? 0.24 : 0.26) * shadowFade;
          const sym = dens > 0.15 ? ":" : dens > 0.07 ? "." : " ";
          if (sym !== " ") {
            writeCell(col, row, sym, sh.r, sh.g, sh.b, 80);
          }
        }
      }
    }
  }

  const padX = scalePx * (params.boundsPad?.x ?? 0.96);
  const padTop = scalePx * (params.boundsPad?.top ?? 1.18);
  const padBot = scalePx * (params.boundsPad?.bottom ?? 0.28);
  const minCol = Math.max(0, Math.floor((worldX - padX - offsetX) / cellW));
  const maxCol = Math.min(cols - 1, Math.ceil((worldX + padX - offsetX) / cellW));
  const minRow = Math.max(0, Math.floor((bodyBaseY - padTop - offsetY) / cellH));
  const maxRow = Math.min(rows - 1, Math.ceil((bodyBaseY + padBot - offsetY) / cellH));

  const cellLocalW = cellW * invScale;
  const cellLocalH = cellH * invScale;
  const missCutoff = cellLocalH * 0.62;

  const centerHit = createRayHit();
  const subHit = createRayHit();
  const savedHit = createRayHit();

  for (let row = minRow; row <= maxRow; row++) {
    const cellTopPx = offsetY + row * cellH;
    const wyCenter = (bodyBaseY - (cellTopPx + cellH * 0.5)) * invScale;

    for (let col = minCol; col <= maxCol; col++) {
      const cellLeftPx = offsetX + col * cellW;
      const wxCenter = (cellLeftPx + cellW * 0.5 - worldX) * invScale;

      const hitCenter = traceSdfRay(
        volume,
        wxCenter,
        wyCenter,
        !isSilhouette,
        centerHit,
      );

      if (!hitCenter && centerHit.minDist > missCutoff) {
        continue;
      }

      const checkEdge = isSilhouette || !hitCenter || centerHit.nz < 0.36;
      if (!checkEdge) {
        const shaded = volume.shadeMaterial(centerHit.mat, centerHit, lighting, isShadedMono);
        const sym = sampleSculptGlyph(shaded.weight, col, row);
        if (sym !== " ") {
          writeCell(
            col,
            row,
            sym,
            shaded.r,
            shaded.g,
            shaded.b,
            laneDepthOffset + centerHit.depth,
          );
        }
        continue;
      }

      let hitsCount = 0;
      let v0 = 0;
      let v1 = 0;
      let v2 = 0;
      let v3 = 0;
      let v4 = 0;
      let v5 = 0;
      let hasSample = hitCenter;
      if (hitCenter) {
        savedHit.hit = true;
        savedHit.lx = centerHit.lx;
        savedHit.ly = centerHit.ly;
        savedHit.lz = centerHit.lz;
        savedHit.nx = centerHit.nx;
        savedHit.ny = centerHit.ny;
        savedHit.nz = centerHit.nz;
        savedHit.mat = centerHit.mat;
        savedHit.depth = centerHit.depth;
      }

      for (let k = 0; k < 6; k++) {
        const sx = wxCenter + (SAMPLE_CIRCLES[k][0] - 0.5) * cellLocalW;
        const sy = wyCenter - (SAMPLE_CIRCLES[k][1] - 0.5) * cellLocalH;
        if (traceSdfRay(volume, sx, sy, !hasSample && !isSilhouette, subHit)) {
          hitsCount++;
          if (!hasSample) {
            hasSample = true;
            savedHit.hit = true;
            savedHit.lx = subHit.lx;
            savedHit.ly = subHit.ly;
            savedHit.lz = subHit.lz;
            savedHit.nx = subHit.nx;
            savedHit.ny = subHit.ny;
            savedHit.nz = subHit.nz;
            savedHit.mat = subHit.mat;
            savedHit.depth = subHit.depth;
          }
          if (k === 0) v0 = 1;
          else if (k === 1) v1 = 1;
          else if (k === 2) v2 = 1;
          else if (k === 3) v3 = 1;
          else if (k === 4) v4 = 1;
          else v5 = 1;
        }
      }

      if (hitsCount === 0 || !hasSample) continue;

      if (isSilhouette) {
        const sym = matcher.match(v0, v1, v2, v3, v4, v5, contrast);
        if (sym !== " ") {
          const mi = lighting.monoInk;
          writeCell(col, row, sym, mi.r, mi.g, mi.b, laneDepthOffset + savedHit.depth);
        }
        continue;
      }

      const shaded = volume.shadeMaterial(savedHit.mat, savedHit, lighting, isShadedMono);

      let sym: string;
      if (hitsCount === 6) {
        sym = sampleSculptGlyph(shaded.weight, col, row);
      } else {
        const w = Math.max(0.46, shaded.weight);
        sym = matcher.match(
          v0 * w,
          v1 * w,
          v2 * w,
          v3 * w,
          v4 * w,
          v5 * w,
          contrast,
        );
      }

      if (sym !== " ") {
        writeCell(
          col,
          row,
          sym,
          shaded.r,
          shaded.g,
          shaded.b,
          laneDepthOffset + savedHit.depth,
        );
      }
    }
  }
}

export interface SkeletonSegment {
  a: { x: number; y: number; z: number };
  b: { x: number; y: number; z: number };
  color: RGB;
  depth: number;
}

export interface SkeletonJoint {
  pos: { x: number; y: number; z: number };
  glyph: string;
  color: RGB;
  depth: number;
}

export interface SkeletonTransform {
  heading: number;
  worldX: number;
  groundY: number;
  jumpOffset: number;
  altitudeY?: number;
  screenLiftPx?: number;
  scalePx: number;
}

export function renderWireframeSkeleton(
  segments: ReadonlyArray<SkeletonSegment>,
  joints: ReadonlyArray<SkeletonJoint>,
  transform: SkeletonTransform,
  writeCell: CellWriter,
  viewport: ViewportMetrics,
): void {
  const ch = Math.cos(transform.heading);
  const sh = Math.sin(transform.heading);
  const { cellW, cellH, offsetX, offsetY } = viewport;
  const elev = transform.jumpOffset + (transform.altitudeY ?? 0);
  const screenLiftPx = transform.screenLiftPx ?? 0;

  const project = (v: { x: number; y: number; z: number }): { col: number; row: number } => {
    const wx = v.x * ch - v.z * sh;
    const wz = v.x * sh + v.z * ch;
    const wy = v.y + elev * 0.4;
    const scrX = transform.worldX + wx * transform.scalePx;
    const scrY = transform.groundY - (wy * CAM_COS_P - wz * CAM_SIN_P) * transform.scalePx - screenLiftPx;
    return {
      col: (scrX - offsetX) / cellW - 0.5,
      row: (scrY - offsetY) / cellH - 0.5,
    };
  };

  for (const seg of segments) {
    const pa = project(seg.a);
    const pb = project(seg.b);
    const dx = pb.col - pa.col;
    const dy = pb.row - pa.row;
    const steps = Math.max(1, Math.ceil(Math.hypot(dx, dy) * 1.5));
    const slope = Math.abs(dx) < 0.01 ? 99 : (dy * 1.65) / dx;
    const sym =
      Math.abs(slope) > 2.4
        ? "|"
        : Math.abs(slope) < 0.42
          ? "-"
          : slope > 0
            ? "\\"
            : "/";
    for (let i = 0; i <= steps; i++) {
      const t = i / steps;
      writeCell(
        Math.round(pa.col + dx * t),
        Math.round(pa.row + dy * t),
        sym,
        seg.color.r,
        seg.color.g,
        seg.color.b,
        seg.depth,
      );
    }
  }

  for (const j of joints) {
    const p = project(j.pos);
    writeCell(
      Math.round(p.col),
      Math.round(p.row),
      j.glyph,
      j.color.r,
      j.color.g,
      j.color.b,
      j.depth,
    );
  }
}

export function clampLocalCoord(v: number, lo: number, hi: number): number {
  return clamp(v, lo, hi);
}
