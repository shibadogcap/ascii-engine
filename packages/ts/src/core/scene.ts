import type { CellWriter, ViewportMetrics } from "./grid";
import { clamp, type RGB } from "./math";

export type DayPhase = "morning" | "day" | "sunset" | "night";

export type ThemeId = DayPhase | "light";

export interface ThemeBlendInfo {
  from: ThemeId;
  to: ThemeId;
  t: number;
}

export interface SceneLighting {
  isDark: boolean;
  background: string;
  lightDir: readonly [number, number, number];
  rimColor: RGB;
  rimStrength: number;
  monoInk: RGB;
  monoMid: RGB;
  monoMuted: RGB;
  monoAccent: RGB;
  shadow: RGB;
  ball: RGB;
  themeId: ThemeId;
  themeBlend: ThemeBlendInfo;
}

export function depthForZ(z: number): number {
  const clamped = Math.max(0, Math.min(1, z));
  return 65 - clamped * 55;
}

export interface StagePerch {
  id: string;
  x: number;
  z: number;
  y: number;
  width: number;
  kinds: ReadonlyArray<"bird" | "jump" | "any">;
}

export interface WaterZoneInfo {
  mode: "all" | "front";
  surfaceY: number;
  shoreZ: number;
  shoreWaveAmp: number;
  shoreWaveFreq?: number;
  depthRange: readonly [number, number];
}

export interface SceneSpace {
  kind: string;
  horizonY: number;
  floorBottomY: number;
  perspectivePow: number;
  waterZone?: WaterZoneInfo;
  perches?: ReadonlyArray<StagePerch>;
  zToScreenY(z: number, cssH: number): number;
  screenYToZ(screenY: number, cssH: number): number;
  getZSlope(z: number): number;
  getDepthScale(z: number): number;
  getActorScalePx(cssW: number, cssH: number, z: number, size: number): number;
  shoreZAt?(normX: number, time?: number): number;
  isPointInWater?(normX: number, z: number, time?: number): boolean;
}

export const DEFAULT_YARD_TOP_Y = 0.45;
export const DEFAULT_YARD_BOT_Y = 0.89;
export const DEFAULT_YARD_PERSP_POW = 1.38;

export interface PerspectiveGroundSpaceOptions {
  kind?: string;
  horizonY?: number;
  floorBottomY?: number;
  perspectivePow?: number;
  scaleRange?: readonly [number, number];
  waterZone?: WaterZoneInfo;
  perches?: ReadonlyArray<StagePerch>;
}

export function createPerspectiveGroundSpace(
  opts: PerspectiveGroundSpaceOptions = {},
): SceneSpace {
  const kind = opts.kind ?? "perspective_ground";
  const horizonY = opts.horizonY ?? DEFAULT_YARD_TOP_Y;
  const floorBottomY = opts.floorBottomY ?? DEFAULT_YARD_BOT_Y;
  const perspectivePow = opts.perspectivePow ?? DEFAULT_YARD_PERSP_POW;
  const scaleMin = opts.scaleRange?.[0] ?? 0.42;
  const scaleMax = opts.scaleRange?.[1] ?? 1.2;
  const span = Math.max(0.05, floorBottomY - horizonY);
  const waterZone = opts.waterZone;
  const perches = opts.perches;

  const computeShoreZ = (normX: number, time = 0): number => {
    if (!waterZone) return 1.2;
    if (waterZone.mode === "all") return 0;
    const freq = waterZone.shoreWaveFreq ?? 1.0;
    const w1 = Math.sin(normX * Math.PI * 1.45 * freq + 0.4 + time * 0.45) * waterZone.shoreWaveAmp;
    const w2 = Math.cos(normX * Math.PI * 3.1 * freq - 0.6) * waterZone.shoreWaveAmp * 0.35;
    return Math.max(0.12, Math.min(0.88, waterZone.shoreZ + w1 + w2));
  };

  return {
    kind,
    horizonY,
    floorBottomY,
    perspectivePow,
    waterZone,
    perches,
    shoreZAt: computeShoreZ,
    isPointInWater(normX: number, z: number, time = 0): boolean {
      if (!waterZone) return false;
      if (waterZone.mode === "all") return true;
      return z >= computeShoreZ(normX, time);
    },
    zToScreenY(z: number, cssH: number): number {
      const cz = clamp(z, 0, 1);
      return cssH * (horizonY + Math.pow(cz, perspectivePow) * span);
    },
    screenYToZ(screenY: number, cssH: number): number {
      const norm = clamp((screenY / Math.max(1, cssH) - horizonY) / span, 0, 1);
      return clamp(Math.pow(norm, 1 / perspectivePow), 0.06, 0.96);
    },
    getZSlope(z: number): number {
      return Math.max(0.32, perspectivePow * Math.pow(Math.max(0.04, z), perspectivePow - 1));
    },
    getDepthScale(z: number): number {
      return scaleMin + clamp(z, 0, 1) * (scaleMax - scaleMin);
    },
    getActorScalePx(cssW: number, cssH: number, z: number, size: number): number {
      const base = Math.min(cssW * 0.19, cssH * 0.34);
      const minS = Math.min(44, cssH * 0.28, cssW * 0.22);
      const maxS = Math.min(230, cssH * 0.44, cssW * 0.35);
      const clamped = clamp(base, minS, Math.max(minS, maxS));
      return clamped * size * (scaleMin + clamp(z, 0, 1) * (scaleMax - scaleMin));
    },
  };
}

export interface FloatingParticle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
  maxLife: number;
  glyph: string;
  subtle: boolean;
  kind?: "sleep" | "dust" | "spark" | "bark" | "bubble";
}

export interface PointerState {
  active: boolean;
  x: number;
  y: number;
}

export interface PropUpdateContext {
  dt: number;
  viewport: ViewportMetrics;
  space: SceneSpace;
  getHolderAttachPoint(actorId: number): { x: number; z: number; h: number } | null;
}

export interface PropRenderContext {
  writeCell: CellWriter;
  viewport: ViewportMetrics;
  space: SceneSpace;
  lighting: SceneLighting;
}

export interface SceneProp {
  readonly kind: string;
  active: boolean;
  x: number;
  z: number;
  h: number;
  update(ctx: PropUpdateContext): void;
  render(ctx: PropRenderContext): void;
}
