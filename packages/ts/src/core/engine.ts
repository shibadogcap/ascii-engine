import type {
  HeadlessSceneOptions,
  SceneController,
  SceneEngineOptions,
  ShibaTheme,
} from "../types";
import type { BackgroundStyle, GeoLocation, SkyAstronomy } from "../env/astronomy";
import type { WeatherOption, WeatherSnapshot } from "../env/weather";
import {
  type BackgroundDefinition,
  createBackground,
  getBackgroundDefinition,
  listBackgrounds,
  type SceneBackground,
} from "./background";
import {
  type CharacterActor,
  type CharacterCastItem,
  type CharacterRenderStyle,
  type CharacterSpeciesDefinition,
  createCharacterActor,
  getCharacterSpecies,
  listCharacterSpecies,
} from "./character";
import { CellGrid, type ViewportMetrics } from "./grid";
import { createRng } from "./math";
import { BallProp } from "./props";
import {
  createPerspectiveGroundSpace,
  depthForZ,
  type DayPhase,
  type FloatingParticle,
  type PointerState,
  type SceneLighting,
  type SceneProp,
  type SceneSpace,
} from "./scene";
import { ShapeVectorMatcher } from "./shapeVectors";

const DEFAULT_FONT =
  '"JetBrains Mono", "SF Mono", "Cascadia Code", "Fira Code", ui-monospace, Menlo, Consolas, monospace';

const CELL_ASPECT = 0.58;
const MAX_QUERY_CAST = 6;

function resolveActorsOverlap(
  actors: ReadonlyArray<CharacterActor>,
  dt: number,
  viewport: ViewportMetrics,
  space: SceneSpace,
): void {
  if (actors.length < 2 || viewport.cssW <= 0 || viewport.cssH <= 0) return;
  const yardW = Math.max(1, viewport.cssW);
  const yardH = Math.max(1, viewport.cssH * Math.max(0.05, space.floorBottomY - space.horizonY));
  const pushRate = Math.min(1, dt * 3.0);

  for (let i = 0; i < actors.length; i++) {
    const a = actors[i];
    if (a.ignoreOverlap) continue;
    for (let j = i + 1; j < actors.length; j++) {
      const b = actors[j];
      if (b.ignoreOverlap) continue;

      const ba = a.getBounds(viewport, space);
      const bb = b.getBounds(viewport, space);
      const cyA = ba.centerY ?? ba.groundY - ba.scalePx * 0.44;
      const cyB = bb.centerY ?? bb.groundY - bb.scalePx * 0.44;
      if (Math.abs(cyA - cyB) > (ba.scalePx + bb.scalePx) * 0.56) continue;

      const avgZ = (a.z + b.z) * 0.5;
      const zSlope = space.getZSlope(avgZ);
      const dx = (b.x - a.x) * yardW;
      const dz = ((b.z - a.z) * yardH * zSlope) / 0.8;
      const dist = Math.hypot(dx, dz);
      const minCenterDist = (ba.overlapRadiusPx + bb.overlapRadiusPx) * 0.68;

      if (dist < minCenterDist) {
        const nx = dist > 1e-3 ? dx / dist : 1;
        const nz = dist > 1e-3 ? dz / dist : 0;
        const depth = (minCenterDist - dist) * pushRate;

        const spdA = a.speed ?? 0.5;
        const spdB = b.speed ?? 0.5;
        const aStill = spdA < 0.04;
        const bStill = spdB < 0.04;
        let wA = 0.5;
        let wB = 0.5;
        if (aStill && !bStill) {
          wA = 0.08;
          wB = 0.92;
        } else if (bStill && !aStill) {
          wA = 0.92;
          wB = 0.08;
        } else {
          const sumS = spdA + spdB;
          if (sumS > 0.08) {
            wA = Math.max(0.2, Math.min(0.8, spdA / sumS));
            wB = 1 - wA;
          }
        }

        const shiftX = (nx * depth) / yardW;
        const shiftZ = (nz * depth * 0.8) / (yardH * zSlope);
        a.applyOverlapNudge?.(-shiftX * wA, -shiftZ * wA, viewport, space);
        b.applyOverlapNudge?.(shiftX * wB, shiftZ * wB, viewport, space);
      }
    }
  }
}

interface OutdoorLikeBackground extends SceneBackground {
  setTheme?(theme: ShibaTheme): void;
  onSystemThemeChange?(): boolean;
  setTime?(time: Date | string | number | null): void;
  getAstronomy?(): SkyAstronomy;
  setWeather?(weather: WeatherOption): void;
  getWeather?(): WeatherSnapshot;
  refreshWeather?(): Promise<WeatherSnapshot>;
  setBgStyle?(style: BackgroundStyle): void;
  getBgStyle?(): BackgroundStyle;
}

const FALLBACK_LOCATION: Required<GeoLocation> = {
  lat: 35.6762,
  lon: 139.6503,
  tzOffsetMin: 540,
  label: "東京",
};

const FALLBACK_WEATHER: WeatherSnapshot = {
  kind: "clear",
  labelJa: "晴れ",
  cloudCover: 0.25,
  source: "fallback",
};

function createEmptyFallbackBackground(): SceneBackground {
  const space: SceneSpace = createPerspectiveGroundSpace();
  const lighting: SceneLighting = {
    isDark: false,
    background: "#f4f6f3",
    lightDir: [-0.34, 0.78, 0.52],
    rimColor: { r: 255, g: 250, b: 238 },
    rimStrength: 0.2,
    monoInk: { r: 28, g: 36, b: 46 },
    monoMid: { r: 90, g: 106, b: 122 },
    monoMuted: { r: 138, g: 158, b: 176 },
    monoAccent: { r: 186, g: 98, b: 42 },
    shadow: { r: 134, g: 148, b: 138 },
    ball: { r: 192, g: 76, b: 52 },
    themeId: "day",
    themeBlend: { from: "day", to: "day", t: 1 },
  };
  return {
    id: "fallback",
    update() {},
    render() {},
    getLighting: () => lighting,
    getSpace: () => space,
    getDayPhase: () => "day",
  };
}

function resolveInitialBackground(
  requestedBg: string,
  bgOpts: Record<string, unknown>,
  rng: () => number,
): SceneBackground {
  if (getBackgroundDefinition(requestedBg)) {
    return createBackground(requestedBg, bgOpts, rng);
  }
  const first = listBackgrounds()[0];
  if (first) return createBackground(first.id, bgOpts, rng);
  return createEmptyFallbackBackground();
}

function buildActorsFromCast(
  castItems: CharacterCastItem[],
  defaultSpecies: string,
  defaultVariant: string | undefined,
  rng: () => number,
): CharacterActor[] {
  const out: CharacterActor[] = [];
  for (let idx = 0; idx < castItems.length; idx++) {
    const item = castItems[idx];
    const sp = item.species ?? defaultSpecies;
    const specDef = getCharacterSpecies(sp);
    if (!specDef) continue;
    const vr =
      item.variant ??
      item.coat ??
      (sp === defaultSpecies ? defaultVariant : undefined) ??
      specDef.defaultVariant;
    out.push(
      createCharacterActor(
        sp,
        idx,
        {
          ...item,
          species: sp,
          variant: vr,
        },
        rng,
      ),
    );
  }
  return out;
}

function renderParticlesToGrid(
  particles: FloatingParticle[],
  grid: CellGrid,
  viewport: ViewportMetrics,
  lighting: SceneLighting,
  charStyle: CharacterRenderStyle,
): void {
  if (particles.length === 0) return;
  if (charStyle !== "full" && charStyle !== "shaded") return;

  for (const p of particles) {
    const t = p.life / Math.max(0.01, p.maxLife);
    if (t < 0.04 || t > 0.96) continue;

    const baseCol = Math.round((p.x - viewport.offsetX) / viewport.cellW - 0.5);
    const row = Math.round((p.y - viewport.offsetY) / viewport.cellH - 0.5);

    let text = p.glyph;
    let colRgb = p.subtle ? lighting.monoMuted : lighting.monoAccent;

    if (p.kind === "sleep") {
      text = t < 0.2 ? "z" : t < 0.68 ? "Z" : t < 0.88 ? "z" : ".";
      colRgb = t < 0.68 ? lighting.monoMid : lighting.monoMuted;
    } else if (p.kind === "spark") {
      text = t < 0.65 ? "*" : t < 0.85 ? "+" : ".";
    } else if (p.kind === "dust") {
      text = t < 0.5 ? "," : ".";
    }

    const startCol = baseCol - Math.floor(text.length / 2);
    for (let i = 0; i < text.length; i++) {
      grid.write(startCol + i, row, text[i], colRgb.r, colRgb.g, colRgb.b, 2);
    }
  }
}

export class HeadlessScene {
  private readonly matcher: ShapeVectorMatcher;
  private rng: () => number;
  private background: SceneBackground;
  private actors: CharacterActor[] = [];
  private defaultSpecies: string;
  private defaultVariant?: string;
  private charStyle: CharacterRenderStyle;
  private contain: boolean;
  private contrast: number;

  readonly cols: number;
  readonly rows: number;
  readonly cellW: number;
  readonly cellH: number;
  readonly grid = new CellGrid();

  private readonly ballProp = new BallProp();
  private readonly props: SceneProp[] = [this.ballProp];
  private readonly particles: FloatingParticle[] = [];
  private elapsed = 0;
  private still: boolean;

  constructor(options: HeadlessSceneOptions = {}) {
    this.cols = Math.max(20, options.cols ?? 100);
    this.rows = Math.max(10, options.rows ?? 32);
    this.cellW = options.cellW ?? 8;
    this.cellH = options.cellH ?? 16;
    this.still = options.still ?? true;
    this.contain = options.contain ?? true;
    this.contrast = options.contrast ?? 1.9;
    this.charStyle = options.characterStyle ?? options.shibaStyle ?? options.stage ?? "full";
    this.matcher = new ShapeVectorMatcher(options.fontFamily ?? DEFAULT_FONT);
    this.rng = createRng(options.seed ?? 20260408);

    const requestedBg = options.background ?? "outdoor";
    this.background = resolveInitialBackground(
      requestedBg,
      {
        ...(options.backgroundOptions ?? {}),
        theme: options.theme,
        time: options.time,
        location: options.location,
        weather: options.weather,
        bgStyle: options.bgStyle,
        environment: options.environment,
        still: this.still,
      },
      this.rng,
    );

    const requestedSpecies = options.species ?? "shiba";
    this.defaultSpecies = getCharacterSpecies(requestedSpecies)
      ? requestedSpecies
      : (listCharacterSpecies()[0]?.id ?? requestedSpecies);
    this.defaultVariant = options.variant ?? options.coat;

    const isNight = this.background.getDayPhase() === "night";
    const defaultBeh = options.behavior ?? (isNight ? "nap" : "trot");
    const castSize = options.size ?? 1.0;
    const sourceCast =
      options.cast && options.cast.length > 0
        ? options.cast
        : [
            {
              species: this.defaultSpecies,
              variant: this.defaultVariant,
              size: castSize,
              x: 0.5,
              lane: 0.6,
              facing: 1 as const,
              behavior: defaultBeh,
            },
          ];

    this.actors = buildActorsFromCast(
      sourceCast.map((item) => ({
        ...item,
        behavior: item.behavior ?? defaultBeh,
      })),
      this.defaultSpecies,
      this.defaultVariant,
      this.rng,
    );

    if (options.heading !== undefined) {
      this.setHeadingAll(options.heading);
    }

    this.grid.resize(this.cols, this.rows);
    this.render();
  }

  getViewport(): ViewportMetrics {
    return {
      cols: this.cols,
      rows: this.rows,
      cssW: this.cols * this.cellW,
      cssH: this.rows * this.cellH,
      cellW: this.cellW,
      cellH: this.cellH,
      offsetX: 0,
      offsetY: 0,
    };
  }

  setHeadingAll(headingRad: number): void {
    for (const actor of this.actors) {
      (actor as unknown as { heading?: number }).heading = headingRad;
      actor.snapStill?.();
    }
    this.render();
  }

  setBehaviorAll(behavior: string): void {
    this.ballProp.reset();
    for (const actor of this.actors) {
      actor.setBehavior(behavior, 7);
      if (this.still) actor.snapStill?.();
    }
    this.render();
  }

  setTheme(theme: ShibaTheme): void {
    (this.background as OutdoorLikeBackground).setTheme?.(theme);
    this.render();
  }

  setSpecies(species: string, variant?: string): void {
    const def = getCharacterSpecies(species);
    if (!def) throw new Error(`Unknown character species "${species}".`);
    this.defaultSpecies = species;
    this.defaultVariant = variant ?? def.defaultVariant;
    this.actors = buildActorsFromCast(
      [
        {
          species,
          variant: this.defaultVariant,
          size: 1.0,
          x: 0.5,
          lane: 0.6,
          facing: 1,
          behavior: this.background.getDayPhase() === "night" ? "nap" : "trot",
        },
      ],
      species,
      this.defaultVariant,
      this.rng,
    );
    this.render();
  }

  tossBall(normX = 0.7, normY = 0.55): void {
    const space = this.background.getSpace();
    const targetZ = space.screenYToZ(normY * this.rows * this.cellH, this.rows * this.cellH);
    this.ballProp.toss(normX, targetZ);
    const dayPhase = this.background.getDayPhase();
    for (const a of this.actors) {
      if (!a.isVisitor) a.onEvent?.({ type: "prop_spawned", prop: this.ballProp, dayPhase });
    }
  }

  step(dt: number, steps = 1): void {
    const viewport = this.getViewport();
    for (let s = 0; s < steps; s++) {
      this.elapsed += dt;
      this.background.update({ dt, viewport, still: false, rng: this.rng });
      const dayPhase = this.background.getDayPhase();
      const space = this.background.getSpace();
      const lighting = this.background.getLighting();
      for (const prop of this.props) {
        prop.update({
          dt,
          viewport,
          space,
          getHolderAttachPoint: (id) =>
            this.actors.find((a) => a.id === id)?.getPropAttachPoint?.(prop.kind, viewport, space) ?? null,
        });
      }
      for (const actor of this.actors) {
        actor.update({
          dt,
          viewport,
          space,
          lighting,
          dayPhase,
          contain: this.contain,
          peers: this.actors,
          pointer: null,
          props: this.props,
          particles: this.particles,
          rng: this.rng,
        });
      }
      resolveActorsOverlap(this.actors, dt, viewport, space);
      for (let i = this.particles.length - 1; i >= 0; i--) {
        const p = this.particles[i];
        p.life += dt;
        p.x += p.vx * dt;
        p.y += p.vy * dt;
        if (p.life >= p.maxLife) this.particles.splice(i, 1);
      }
    }
    this.render();
  }

  render(): void {
    const viewport = this.getViewport();
    this.background.update({ dt: 0, viewport, still: this.still, rng: this.rng });
    const lighting = this.background.getLighting();
    const space = this.background.getSpace();
    this.grid.clear();
    this.background.render({ writeCell: this.grid.write, viewport, elapsed: this.elapsed });
    const sorted = [...this.actors].sort((a, b) => a.z - b.z);
    for (let i = 0; i < sorted.length; i++) {
      sorted[i].render({
        writeCell: this.grid.write,
        viewport,
        space,
        lighting,
        style: this.charStyle,
        matcher: this.matcher,
        contrast: this.contrast,
        laneDepthOffset: depthForZ(sorted[i].z) + (sorted.length - i) * 0.02,
      });
    }
    for (const prop of this.props) {
      prop.render({ writeCell: this.grid.write, viewport, space, lighting });
    }
    renderParticlesToGrid(this.particles, this.grid, viewport, lighting, this.charStyle);
  }

  toPlainText(): string {
    return this.grid.toAsciiText();
  }

  toAnsiText(): string {
    return this.grid.toAnsiText(this.background.getLighting().background);
  }

  toSvg(opts?: { fontSize?: number; title?: string }): string {
    return this.grid.toSvg(this.background.getLighting().background, opts);
  }

  destroy(): void {
    this.background.destroy?.();
  }
}

export function createHeadlessScene(options: HeadlessSceneOptions = {}): HeadlessScene {
  return new HeadlessScene(options);
}

export class SceneEngine implements SceneController {
  private readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D;

  private matcher: ShapeVectorMatcher;
  private rng: () => number;

  private background: SceneBackground;
  private defaultSpecies: string;
  private defaultVariant?: string;

  private charStyle: CharacterRenderStyle;
  private pointerEnabled: boolean;
  private still: boolean;
  private maxFps: number;
  private contain: boolean;
  private cellHeightOption: number | "auto";
  private cellHeight = 9;
  private explicitWidth?: number;
  private explicitHeight?: number;
  private explicitDpr?: number;
  private pauseWhenHidden: boolean;
  private hiddenByObserver = false;
  private hiddenByTab = false;
  private contrast: number;
  private fontFamily: string;

  private cssW = 0;
  private cssH = 0;
  private dpr = 1;
  private cols = 0;
  private rows = 0;
  private cellW = 0;
  private offsetX = 0;
  private offsetY = 0;
  private readonly grid = new CellGrid();

  private actors: CharacterActor[] = [];
  private visitor: CharacterActor | null = null;
  private visitorScenario: "tag" | "stroll" | "dance" | "hangout" = "tag";
  private lastVisitorScenario: "tag" | "stroll" | "dance" | "hangout" | null = null;
  private visitorPhase: "idle" | "greet" | "act1" | "act2" | "farewell" | "leave" = "idle";
  private visitorTimer = 0;
  private visitorCooldown = 290;
  private visitorNextId = 100;

  private readonly ballProp = new BallProp();
  private readonly props: SceneProp[] = [this.ballProp];
  private readonly particles: FloatingParticle[] = [];

  private pointer: PointerState = { active: false, x: 0, y: 0 };
  private readonly rgbCache = new Map<number, string>();
  private canBatchRuns = false;

  private rafId: number | null = null;
  private lastFrameTs = 0;
  private elapsed = 0;
  private paused = false;
  private destroyed = false;

  private resizeObserver: ResizeObserver | null = null;
  private intersectionObserver: IntersectionObserver | null = null;
  private mediaQuery: MediaQueryList | null = null;

  constructor(
    canvas: HTMLCanvasElement,
    cast?: CharacterCastItem[],
    options: SceneEngineOptions = {},
  ) {
    this.canvas = canvas;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("SceneEngine: 2D canvas context unavailable.");
    this.ctx = ctx;

    const respectReduced = options.respectReducedMotion ?? true;
    const prefersReduced =
      respectReduced &&
      typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;

    this.still = options.still ?? prefersReduced;
    this.maxFps = options.maxFps && options.maxFps > 0 ? options.maxFps : 60;
    this.charStyle = options.characterStyle ?? options.shibaStyle ?? options.stage ?? "full";
    this.pointerEnabled = options.pointer ?? true;
    this.contain = options.contain ?? true;
    this.cellHeightOption = options.cellHeight ?? "auto";
    this.explicitWidth = options.width;
    this.explicitHeight = options.height;
    this.explicitDpr = options.dpr;
    this.pauseWhenHidden = options.pauseWhenHidden ?? true;
    this.contrast = options.contrast ?? 1.9;
    this.fontFamily = options.fontFamily ?? DEFAULT_FONT;

    this.rng = createRng(options.seed ?? 20260408);
    this.visitorCooldown = 270 + this.rng() * 60;
    this.matcher = new ShapeVectorMatcher(this.fontFamily);

    const requestedBg = options.background ?? "outdoor";
    this.background = resolveInitialBackground(
      requestedBg,
      {
        ...(options.backgroundOptions ?? {}),
        theme: options.theme,
        time: options.time,
        location: options.location,
        weather: options.weather,
        bgStyle: options.bgStyle,
        environment: options.environment,
        still: this.still,
      },
      this.rng,
    );

    const requestedSpecies = options.species ?? "shiba";
    this.defaultSpecies = getCharacterSpecies(requestedSpecies)
      ? requestedSpecies
      : (listCharacterSpecies()[0]?.id ?? requestedSpecies);
    this.defaultVariant = options.variant ?? options.coat;

    const isNight = this.background.getDayPhase() === "night";
    const effectiveCast = cast && cast.length > 0 ? cast : options.cast;
    const defaultItem: CharacterCastItem = {
      species: this.defaultSpecies,
      variant: this.defaultVariant,
      size: 1.0,
      x: 0.46,
      lane: 0.58,
      facing: 1,
      behavior: isNight ? "nap" : "trot",
    };
    const sourceCast = effectiveCast && effectiveCast.length > 0 ? effectiveCast : [defaultItem];
    const initialCast = sourceCast.map((item) =>
      item.behavior === undefined && isNight ? { ...item, behavior: "nap" } : item,
    );
    this.setCast(initialCast);
    this.syncSize();
    this.bindEvents();

    if (this.still) {
      this.renderFrame(0);
    } else {
      this.startLoop();
    }
  }

  private getViewport(): ViewportMetrics {
    return {
      cols: this.cols,
      rows: this.rows,
      cssW: this.cssW,
      cssH: this.cssH,
      cellW: this.cellW,
      cellH: this.cellHeight,
      offsetX: this.offsetX,
      offsetY: this.offsetY,
    };
  }

  setCast(cast: CharacterCastItem[]): void {
    const fallbackItem: CharacterCastItem = {
      species: this.defaultSpecies,
      variant: this.defaultVariant,
      size: 1.0,
      x: 0.46,
      lane: 0.58,
      facing: 1,
      behavior: "trot",
    };
    const items = cast.length > 0 ? cast : [fallbackItem];
    this.visitor = null;
    this.visitorPhase = "idle";
    this.visitorTimer = 0;
    this.actors = buildActorsFromCast(items, this.defaultSpecies, this.defaultVariant, this.rng);
    if (this.still) this.renderFrame(0);
  }

  setSpecies(species: string, variant?: string): void {
    const def = getCharacterSpecies(species);
    if (!def) throw new Error(`Unknown character species "${species}".`);
    this.defaultSpecies = species;
    this.defaultVariant = variant ?? def.defaultVariant;

    const hero = this.actors.find((a) => !a.isVisitor);
    const nextItem: CharacterCastItem = {
      species,
      variant: this.defaultVariant,
      size: hero?.size ?? 1.0,
      x: hero?.x ?? 0.46,
      lane: hero?.z ?? 0.58,
      facing: 1,
      behavior: this.background.getDayPhase() === "night" ? "nap" : "trot",
    };
    this.setCast([nextItem]);
    if (this.paused && !this.still) this.renderFrame(0);
  }

  getSpecies(): string {
    return this.actors[0]?.species ?? this.defaultSpecies;
  }

  listSpecies(): ReadonlyArray<CharacterSpeciesDefinition> {
    return listCharacterSpecies();
  }

  setVariant(variant: string): void {
    this.defaultVariant = variant;
    for (const a of this.actors) {
      if (!a.isVisitor) a.setVariant(variant);
    }
    if (this.still || this.paused) this.renderFrame(0);
  }

  setCoat(coat: string): void {
    this.setVariant(coat);
  }

  setCharacterStyle(style: CharacterRenderStyle): void {
    this.charStyle = style;
    if (this.still || this.paused) this.renderFrame(0);
  }

  setShibaStyle(style: CharacterRenderStyle): void {
    this.setCharacterStyle(style);
  }

  setStage(stage: CharacterRenderStyle): void {
    this.setCharacterStyle(stage);
  }

  setBackground(backgroundId: string, options: Record<string, unknown> = {}): void {
    this.background.destroy?.();
    this.background = resolveInitialBackground(
      backgroundId,
      { still: this.still, ...options },
      this.rng,
    );
    if (this.still || this.paused) this.renderFrame(0);
  }

  getBackground(): SceneBackground {
    return this.background;
  }

  listBackgrounds(): ReadonlyArray<BackgroundDefinition> {
    return listBackgrounds();
  }

  setTheme(theme: ShibaTheme): void {
    (this.background as OutdoorLikeBackground).setTheme?.(theme);
    if (this.still || this.paused) this.renderFrame(0);
  }

  setTime(time: Date | string | number | null): void {
    (this.background as OutdoorLikeBackground).setTime?.(time);
    if (this.still || this.paused) this.renderFrame(0);
  }

  getAstronomy(): SkyAstronomy {
    const bg = this.background as OutdoorLikeBackground;
    if (bg.getAstronomy) return bg.getAstronomy();
    const now = new Date();
    return {
      date: now,
      location: FALLBACK_LOCATION,
      dateLabel: "1970-01-01",
      localHours: 12,
      localMinutes: 0,
      timeLabel: "12:00",
      sun: { altitudeDeg: 45, azimuthDeg: 180, screenX: 0.5, skyY: 0.4, visible: true },
      moon: { altitudeDeg: -30, azimuthDeg: 0, screenX: 0.5, skyY: 1.5, visible: false },
      moonPhase: 0,
      moonAgeDays: 0,
      moonPhaseNameJa: "新月",
      moonIllumination: 0,
      autoTheme: "day",
      twilightFactor: 0,
      nightFactor: 0,
      lightDir: this.background.getLighting().lightDir,
    };
  }

  setWeather(weather: WeatherOption): void {
    (this.background as OutdoorLikeBackground).setWeather?.(weather);
    if (this.still || this.paused) this.renderFrame(0);
  }

  getWeather(): WeatherSnapshot {
    const bg = this.background as OutdoorLikeBackground;
    return bg.getWeather ? bg.getWeather() : FALLBACK_WEATHER;
  }

  async refreshWeather(): Promise<WeatherSnapshot> {
    const bg = this.background as OutdoorLikeBackground;
    if (bg.refreshWeather) {
      const snap = await bg.refreshWeather();
      if (!this.destroyed && (this.still || this.paused)) {
        this.renderFrame(0);
      }
      return snap;
    }
    return FALLBACK_WEATHER;
  }

  setBgStyle(style: BackgroundStyle): void {
    (this.background as OutdoorLikeBackground).setBgStyle?.(style);
    if (this.still || this.paused) this.renderFrame(0);
  }

  setEnvironment(enabled: boolean): void {
    const bg = this.background as OutdoorLikeBackground;
    if (!enabled) bg.setBgStyle?.("none");
    else if (!bg.getBgStyle || bg.getBgStyle() === "none") bg.setBgStyle?.("scenic");
    if (this.still || this.paused) this.renderFrame(0);
  }

  setCellHeight(cellHeight: number | "auto"): void {
    this.cellHeightOption = cellHeight;
    this.syncSize();
    if (this.still || this.paused) this.renderFrame(0);
  }

  setSize(width?: number, height?: number): void {
    this.explicitWidth = width;
    this.explicitHeight = height;
    this.syncSize();
    if (this.still || this.paused) this.renderFrame(0);
  }

  setBehaviorAll(behavior: string): void {
    this.ballProp.reset();
    for (const actor of this.actors) {
      actor.setBehavior(behavior, 7);
    }
    if (this.still || this.paused) {
      for (const actor of this.actors) actor.snapStill?.();
      this.renderFrame(0);
    }
  }

  setHeadingAll(headingRad: number): void {
    for (const actor of this.actors) {
      (actor as unknown as { heading?: number }).heading = headingRad;
      actor.snapStill?.();
    }
    if (this.still || this.paused) this.renderFrame(0);
  }

  setActorScaleAll(size: number): void {
    const clamped = Math.max(0.35, Math.min(3.0, Number.isFinite(size) ? size : 1.0));
    for (const actor of this.actors) {
      (actor as unknown as { size?: number }).size = clamped;
    }
    if (this.still || this.isEffectivelyPaused()) this.renderFrame(0);
  }

  stepOnce(dt = 1 / 30): void {
    if (this.destroyed) return;
    this.renderFrame(Math.max(0.001, Math.min(0.1, dt)));
  }

  toSvg(opts?: { fontSize?: number; title?: string }): string {
    return this.grid.toSvg(this.background.getLighting().background, opts);
  }

  tossBall(normX?: number, normY?: number): void {
    if (this.cssW <= 0 || this.cssH <= 0) return;

    const space = this.background.getSpace();
    let targetX = normX ?? 0.22 + this.rng() * 0.56;
    let targetZ =
      normY !== undefined
        ? space.screenYToZ(normY * this.cssH, this.cssH)
        : 0.18 + this.rng() * 0.56;

    if (normX === undefined && this.actors.length > 0) {
      const hero = this.actors[0];
      targetX = hero.x > 0.5 ? 0.16 + this.rng() * 0.24 : 0.6 + this.rng() * 0.24;
      targetZ = 0.18 + this.rng() * 0.42;
    }

    this.ballProp.toss(targetX, targetZ);

    const dayPhase = this.background.getDayPhase();
    if (this.actors.length > 0) {
      const hero = this.actors[0];
      if (hero.social && hero.social.playMode !== "none") {
        hero.social.playMode = "none";
        hero.social.playPartner = null;
        if (this.visitor && this.visitor.social) {
          this.visitor.social.playMode = "leave";
          this.visitor.social.playPartner = null;
          this.visitorPhase = "leave";
          this.visitorTimer = 10;
        }
      }
      for (const actor of this.actors) {
        if (!actor.isVisitor) {
          actor.onEvent?.({ type: "prop_spawned", prop: this.ballProp, dayPhase });
        }
      }
    }
  }

  petNearest(normX = 0.5, normY = 0.65): void {
    if (this.actors.length === 0) return;
    const space = this.background.getSpace();
    const viewport = this.getViewport();
    const px = normX * this.cssW;
    const py = normY * this.cssH;
    let nearest = this.actors[0];
    let bestDist = Infinity;
    let nearestBounds = nearest.getBounds(viewport, space);
    for (const a of this.actors) {
      const b = a.getBounds(viewport, space);
      const ay = b.centerY ?? (b.groundY - b.scalePx * 0.42);
      const d = Math.hypot(b.screenX - px, ay - py);
      if (d < bestDist) {
        bestDist = d;
        nearest = a;
        nearestBounds = b;
      }
    }
    nearest.onEvent?.({
      type: "pet",
      screenX: nearestBounds.screenX,
      screenY: nearestBounds.groundY,
      particles: this.particles,
    });
  }

  triggerVisitor(species?: string): void {
    if (this.visitor !== null || this.actors.length === 0) return;
    const hero = this.actors[0];
    const targetSpecies = species && getCharacterSpecies(species) ? species : hero.species;
    const specDef = getCharacterSpecies(targetSpecies);
    if (!specDef) return;

    const variantChoices = specDef.variants.filter((v) => v !== hero.variant);
    const guestVariant =
      variantChoices[Math.floor(this.rng() * variantChoices.length)] ??
      specDef.defaultVariant;

    const fromLeft = hero.x >= 0.5;
    const startX = fromLeft ? -0.07 : 1.07;
    const exitX = fromLeft ? 1.16 : -0.16;
    const lane = 0.28 + this.rng() * 0.44;
    const sign: 1 | -1 = this.rng() < 0.5 ? 1 : -1;

    const allScenarios: Array<"tag" | "stroll" | "dance" | "hangout"> = [
      "tag",
      "stroll",
      "dance",
      "hangout",
    ];
    const pool = allScenarios.filter((s) => s !== this.lastVisitorScenario);
    const scenario = pool[Math.floor(this.rng() * pool.length)] ?? "tag";
    this.visitorScenario = scenario;
    this.lastVisitorScenario = scenario;

    const guest = createCharacterActor(
      targetSpecies,
      this.visitorNextId++,
      {
        species: targetSpecies,
        variant: guestVariant,
        size: 0.93 + this.rng() * 0.1,
        x: startX,
        lane,
        facing: fromLeft ? 1 : -1,
        behavior: "trot",
        collar: true,
      },
      this.rng,
    );
    guest.isVisitor = true;

    if (guest.social && hero.social) {
      guest.social.visitorEntered = false;
      guest.social.exitX = exitX;
      guest.social.playSign = sign;
      guest.social.playMode = "greet";
      guest.social.playPartner = hero;

      hero.social.playSign = sign;
      hero.social.playAnchorX = 0.24 + this.rng() * 0.52;
      hero.social.playAnchorZ = 0.26 + this.rng() * 0.48;
      hero.social.playMode = "greet";
      hero.social.playPartner = guest;
    }

    this.actors.push(guest);
    this.visitor = guest;
    this.visitorPhase = "greet";
    this.visitorTimer = 3.1 + this.rng() * 1.0;
    this.visitorCooldown = 270 + this.rng() * 60;

    if (this.still || this.paused) this.renderFrame(0);
  }

  toAsciiText(): string {
    return this.grid.toAsciiText();
  }

  pause(): void {
    this.paused = true;
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  resume(): void {
    if (this.destroyed || this.still) return;
    this.paused = false;
    this.lastFrameTs = performance.now();
    this.startLoop();
  }

  destroy(): void {
    this.destroyed = true;
    this.pause();
    this.background.destroy?.();
    this.unbindEvents();
  }

  private isEffectivelyPaused(): boolean {
    return (
      this.paused ||
      (this.pauseWhenHidden && (this.hiddenByObserver || this.hiddenByTab))
    );
  }

  private syncRunState(): void {
    if (this.destroyed || this.still) return;
    if (this.isEffectivelyPaused()) {
      if (this.rafId !== null) {
        cancelAnimationFrame(this.rafId);
        this.rafId = null;
      }
    } else if (this.rafId === null) {
      this.startLoop();
    }
  }

  private syncSize(): void {
    const rect =
      typeof this.canvas.getBoundingClientRect === "function"
        ? this.canvas.getBoundingClientRect()
        : { width: this.canvas.width, height: this.canvas.height };
    const rawW = this.explicitWidth ?? (rect.width || this.canvas.width || 640);
    const rawH = this.explicitHeight ?? (rect.height || this.canvas.height || 360);
    const w = Math.max(120, Math.round(rawW));
    const h = Math.max(80, Math.round(rawH));
    const dpr =
      this.explicitDpr ??
      Math.min(2, (typeof window !== "undefined" ? window.devicePixelRatio : 1) || 1);

    this.cssW = w;
    this.cssH = h;
    this.dpr = dpr;

    this.canvas.width = Math.round(w * dpr);
    this.canvas.height = Math.round(h * dpr);

    if (this.cellHeightOption === "auto") {
      const autoH = Math.round(Math.min(w / 82, h / 34) * 2) / 2;
      this.cellHeight = Math.max(7, Math.min(13, autoH));
    } else {
      this.cellHeight = Math.max(6, Math.min(24, this.cellHeightOption));
    }

    const fontStr = `500 ${Math.round(this.cellHeight * 0.94)}px ${this.fontFamily}`;
    this.ctx.save();
    this.ctx.font = fontStr;
    const wM = this.ctx.measureText("M").width;
    const wDot = this.ctx.measureText(".").width;
    const wSpace = this.ctx.measureText(" ").width;
    const wTen = this.ctx.measureText("MMMMMMMMMM").width / 10;
    this.ctx.restore();

    if (
      wM > 3 &&
      Math.abs(wM - wDot) < 0.25 &&
      Math.abs(wM - wSpace) < 0.25 &&
      Math.abs(wM - wTen) < 0.25
    ) {
      this.cellW = wTen;
      this.canBatchRuns = true;
    } else {
      this.cellW = this.cellHeight * CELL_ASPECT;
      this.canBatchRuns = false;
    }

    this.cols = Math.max(20, Math.floor(w / this.cellW));
    this.rows = Math.max(10, Math.floor(h / this.cellHeight));
    this.offsetX = (this.cssW - this.cols * this.cellW) * 0.5;
    this.offsetY = (this.cssH - this.rows * this.cellHeight) * 0.5;
    this.grid.resize(this.cols, this.rows);
  }

  private startLoop(): void {
    if (this.rafId !== null || this.destroyed || this.isEffectivelyPaused()) return;
    this.lastFrameTs = performance.now();
    const minFrameMs = 1000 / this.maxFps - 1;
    const tick = (now: number) => {
      if (this.destroyed || this.isEffectivelyPaused()) {
        this.rafId = null;
        return;
      }
      if (now - this.lastFrameTs < minFrameMs) {
        this.rafId = requestAnimationFrame(tick);
        return;
      }
      const dt = Math.min(0.05, Math.max(0.001, (now - this.lastFrameTs) / 1000));
      this.lastFrameTs = now;
      this.renderFrame(dt);
      this.rafId = requestAnimationFrame(tick);
    };
    this.rafId = requestAnimationFrame(tick);
  }

  private updateVisitorPlaydate(dt: number, dayPhase: DayPhase): void {
    if (this.visitor === null) {
      if (
        this.cssW >= 520 &&
        this.actors.length === 1 &&
        dayPhase !== "night" &&
        !this.ballProp.active
      ) {
        this.visitorCooldown -= dt;
        if (this.visitorCooldown <= 0) {
          this.triggerVisitor();
        }
      }
      return;
    }

    const hero = this.actors[0];
    const guest = this.visitor;
    if (!hero || hero.id === guest.id || !hero.social || !guest.social) {
      this.visitor = null;
      this.visitorPhase = "idle";
      return;
    }

    this.visitorTimer -= dt;
    const sc = this.visitorScenario;

    if (this.visitorPhase === "greet" && this.visitorTimer <= 0) {
      this.visitorPhase = "act1";
      if (sc === "tag") {
        this.visitorTimer = 4.0 + this.rng() * 1.2;
        const guestChasesFirst = this.rng() < 0.5;
        guest.social.playMode = guestChasesFirst ? "chase" : "flee";
        hero.social.playMode = guestChasesFirst ? "flee" : "chase";
      } else if (sc === "stroll") {
        this.visitorTimer = 5.4 + this.rng() * 1.4;
        hero.social.playAnchorX = 0.2 + this.rng() * 0.6;
        hero.social.playAnchorZ = 0.25 + this.rng() * 0.5;
        hero.social.playMode = "stroll";
        guest.social.playMode = "stroll";
      } else if (sc === "dance") {
        this.visitorTimer = 4.8 + this.rng() * 1.4;
        hero.social.playMode = "orbit";
        guest.social.playMode = "orbit";
      } else {
        this.visitorTimer = 3.0 + this.rng() * 1.0;
        hero.social.playAnchorX = 0.3 + this.rng() * 0.4;
        hero.social.playAnchorZ = 0.38 + this.rng() * 0.32;
        hero.social.playMode = "stroll";
        guest.social.playMode = "stroll";
      }
    } else if (this.visitorPhase === "act1" && this.visitorTimer <= 0) {
      this.visitorPhase = "act2";
      if (sc === "tag") {
        this.visitorTimer = 4.0 + this.rng() * 1.2;
        const nextSign: 1 | -1 = hero.social.playSign === 1 ? -1 : 1;
        hero.social.playSign = nextSign;
        guest.social.playSign = nextSign;
        const heroWasChasing = hero.social.playMode === "chase";
        hero.social.playMode = heroWasChasing ? "flee" : "chase";
        guest.social.playMode = heroWasChasing ? "chase" : "flee";
      } else if (sc === "stroll") {
        this.visitorTimer = 3.4 + this.rng() * 1.0;
        if (this.rng() < 0.55) {
          hero.social.playMode = "flee";
          guest.social.playMode = "chase";
        } else {
          hero.social.playMode = "chill";
          guest.social.playMode = "chill";
        }
      } else if (sc === "dance") {
        this.visitorTimer = 3.6 + this.rng() * 1.0;
        hero.social.playMode = "chase";
        guest.social.playMode = "flee";
      } else {
        this.visitorTimer = 5.2 + this.rng() * 1.5;
        hero.social.playMode = "chill";
        guest.social.playMode = "chill";
      }
    } else if (this.visitorPhase === "act2" && this.visitorTimer <= 0) {
      this.visitorPhase = "farewell";
      this.visitorTimer = 1.6 + this.rng() * 0.6;
      hero.social.playMode = "greet";
      guest.social.playMode = "greet";
    } else if (this.visitorPhase === "farewell" && this.visitorTimer <= 0) {
      this.visitorPhase = "leave";
      this.visitorTimer = 12.0;
      hero.social.playMode = "none";
      hero.social.playPartner = null;
      hero.setBehavior(sc === "hangout" ? "stretch" : "sit", 3.4);
      guest.social.exitX = guest.x < 0.5 ? -0.16 : 1.16;
      guest.social.playMode = "leave";
      guest.social.playPartner = null;
    } else if (this.visitorPhase === "leave") {
      if (guest.x < -0.11 || guest.x > 1.11 || this.visitorTimer <= 0) {
        const idx = this.actors.indexOf(guest);
        if (idx !== -1) this.actors.splice(idx, 1);
        this.visitor = null;
        this.visitorPhase = "idle";
        this.visitorCooldown = 270 + this.rng() * 60;
      }
    }
  }

  private resolveActorOverlap(dt: number): void {
    resolveActorsOverlap(this.actors, dt, this.getViewport(), this.background.getSpace());
  }

  private updateWorld(dt: number): void {
    this.elapsed += dt;
    const viewport = this.getViewport();

    this.background.update({
      dt,
      viewport,
      still: this.still,
      rng: this.rng,
      onDayPhaseTransition: (prev, next) => {
        for (const a of this.actors) {
          a.onEvent?.({ type: "day_phase_changed", prev, next });
        }
      },
    });

    const dayPhase = this.background.getDayPhase();
    const space = this.background.getSpace();
    const lighting = this.background.getLighting();

    this.updateVisitorPlaydate(dt, dayPhase);

    for (const prop of this.props) {
      prop.update({
        dt,
        viewport,
        space,
        getHolderAttachPoint: (actorId: number) => {
          const holder = this.actors.find((a) => a.id === actorId);
          return holder?.getPropAttachPoint?.(prop.kind, viewport, space) ?? null;
        },
      });
    }

    const ptr = this.pointerEnabled ? this.pointer : null;
    for (const actor of this.actors) {
      actor.update({
        dt,
        viewport,
        space,
        lighting,
        dayPhase,
        contain: this.contain,
        peers: this.actors,
        pointer: ptr,
        props: this.props,
        particles: this.particles,
        rng: this.rng,
      });
    }

    this.resolveActorOverlap(dt);

    for (let i = this.particles.length - 1; i >= 0; i--) {
      const p = this.particles[i];
      p.life += dt;
      p.x += p.vx * dt;
      p.y += p.vy * dt;
      p.vx *= 0.96;
      if (p.life >= p.maxLife) this.particles.splice(i, 1);
    }
  }

  private renderFrame(dt: number): void {
    if (dt > 0) {
      this.updateWorld(dt);
    } else {
      this.background.update({
        dt: 0,
        viewport: this.getViewport(),
        still: this.still,
        rng: this.rng,
      });
    }

    const viewport = this.getViewport();
    const lighting = this.background.getLighting();
    const space = this.background.getSpace();

    this.grid.clear();
    this.background.render({
      writeCell: this.grid.write,
      viewport,
      elapsed: this.elapsed,
    });

    const sorted = [...this.actors].sort((a, b) => a.z - b.z);
    for (let i = 0; i < sorted.length; i++) {
      const actor = sorted[i];
      const laneDepthOffset = depthForZ(actor.z) + (sorted.length - i) * 0.02;
      actor.render({
        writeCell: this.grid.write,
        viewport,
        space,
        lighting,
        style: this.charStyle,
        matcher: this.matcher,
        contrast: this.contrast,
        laneDepthOffset,
      });
    }

    for (const prop of this.props) {
      prop.render({
        writeCell: this.grid.write,
        viewport,
        space,
        lighting,
      });
    }
    renderParticlesToGrid(this.particles, this.grid, viewport, lighting, this.charStyle);

    const ctx = this.ctx;
    ctx.save();
    ctx.scale(this.dpr, this.dpr);

    ctx.fillStyle = lighting.background;
    ctx.fillRect(0, 0, this.cssW, this.cssH);

    ctx.font = `500 ${Math.round(this.cellHeight * 0.94)}px ${this.fontFamily}`;
    ctx.textBaseline = "middle";

    let lastRgbKey = -1;
    const setColor = (r: number, g: number, b: number) => {
      const key = (r << 16) | (g << 8) | b;
      if (key === lastRgbKey) return;
      lastRgbKey = key;
      let style = this.rgbCache.get(key);
      if (style === undefined) {
        style = `rgb(${r},${g},${b})`;
        if (this.rgbCache.size < 2048) this.rgbCache.set(key, style);
      }
      ctx.fillStyle = style;
    };

    const { cols, rows, cellChar, cellR, cellG, cellB } = this.grid;
    const offsetX = this.offsetX;
    const offsetY = this.offsetY;

    if (this.canBatchRuns) {
      ctx.textAlign = "left";
      for (let row = 0; row < rows; row++) {
        const rowBase = row * cols;
        const drawY = offsetY + (row + 0.52) * this.cellHeight;
        let col = 0;
        while (col < cols) {
          const idx = rowBase + col;
          const sym = cellChar[idx];
          if (sym === " ") {
            col++;
            continue;
          }
          const r = cellR[idx];
          const g = cellG[idx];
          const b = cellB[idx];
          const startCol = col;
          let run = sym;
          let pendingSpaces = "";
          col++;
          while (col < cols) {
            const ni = rowBase + col;
            const ns = cellChar[ni];
            if (ns === " ") {
              if (pendingSpaces.length >= 16) break;
              pendingSpaces += " ";
              col++;
              continue;
            }
            if (cellR[ni] !== r || cellG[ni] !== g || cellB[ni] !== b) break;
            if (pendingSpaces.length > 0) {
              run += pendingSpaces;
              pendingSpaces = "";
            }
            run += ns;
            col++;
          }
          setColor(r, g, b);
          ctx.fillText(run, offsetX + startCol * this.cellW, drawY);
        }
      }
    } else {
      ctx.textAlign = "center";
      for (let row = 0; row < rows; row++) {
        const rowBase = row * cols;
        const drawY = offsetY + (row + 0.52) * this.cellHeight;
        for (let col = 0; col < cols; col++) {
          const idx = rowBase + col;
          const sym = cellChar[idx];
          if (sym === " ") continue;
          setColor(cellR[idx], cellG[idx], cellB[idx]);
          ctx.fillText(sym, offsetX + (col + 0.5) * this.cellW, drawY);
        }
      }
    }

    ctx.restore();
  }

  private readonly onPointerMove = (e: PointerEvent): void => {
    if (!this.pointerEnabled) return;
    const rect = this.canvas.getBoundingClientRect();
    this.pointer.active = true;
    this.pointer.x = e.clientX - rect.left;
    this.pointer.y = e.clientY - rect.top;
  };

  private readonly onPointerLeave = (): void => {
    this.pointer.active = false;
  };

  private readonly onPointerDown = (e: PointerEvent): void => {
    if (!this.pointerEnabled) return;
    const rect = this.canvas.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    const viewport = this.getViewport();
    const space = this.background.getSpace();

    const frontFirst = [...this.actors].sort((a, b) => b.z - a.z);
    for (const a of frontFirst) {
      const bounds = a.getBounds(viewport, space);
      const ay = bounds.centerY ?? (bounds.groundY - bounds.scalePx * 0.44);
      if (Math.hypot(x - bounds.screenX, y - ay) < bounds.hitRadiusPx) {
        a.onEvent?.({
          type: "pet",
          screenX: bounds.screenX,
          screenY: bounds.groundY,
          particles: this.particles,
        });
        return;
      }
    }

    this.tossBall(x / Math.max(1, this.cssW), y / Math.max(1, this.cssH));
  };

  private readonly onThemeChange = (): void => {
    const bg = this.background as OutdoorLikeBackground;
    if (bg.onSystemThemeChange?.()) {
      if (this.still || this.paused) this.renderFrame(0);
    }
  };

  private readonly onVisibilityChange = (): void => {
    if (typeof document === "undefined") return;
    this.hiddenByTab = document.hidden;
    this.syncRunState();
  };

  private bindEvents(): void {
    if (typeof this.canvas.addEventListener === "function") {
      this.canvas.addEventListener("pointermove", this.onPointerMove);
      this.canvas.addEventListener("pointerleave", this.onPointerLeave);
      this.canvas.addEventListener("pointerdown", this.onPointerDown);
    }
    if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
      window.addEventListener("themechange", this.onThemeChange);
    }
    if (typeof document !== "undefined" && this.pauseWhenHidden) {
      document.addEventListener("visibilitychange", this.onVisibilityChange);
    }
    if (typeof ResizeObserver !== "undefined") {
      this.resizeObserver = new ResizeObserver(() => {
        this.syncSize();
        if (this.still || this.isEffectivelyPaused()) this.renderFrame(0);
      });
      this.resizeObserver.observe(this.canvas);
    }
    if (typeof IntersectionObserver !== "undefined" && this.pauseWhenHidden) {
      this.intersectionObserver = new IntersectionObserver(
        (entries) => {
          const entry = entries[entries.length - 1];
          if (!entry) return;
          this.hiddenByObserver = !entry.isIntersecting;
          this.syncRunState();
        },
        { threshold: 0.01 },
      );
      this.intersectionObserver.observe(this.canvas);
    }
    if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
      this.mediaQuery = window.matchMedia("(prefers-color-scheme: dark)");
      this.mediaQuery.addEventListener("change", this.onThemeChange);
    }
  }

  private unbindEvents(): void {
    if (typeof this.canvas.removeEventListener === "function") {
      this.canvas.removeEventListener("pointermove", this.onPointerMove);
      this.canvas.removeEventListener("pointerleave", this.onPointerLeave);
      this.canvas.removeEventListener("pointerdown", this.onPointerDown);
    }
    if (typeof window !== "undefined" && typeof window.removeEventListener === "function") {
      window.removeEventListener("themechange", this.onThemeChange);
    }
    if (typeof document !== "undefined") {
      document.removeEventListener("visibilitychange", this.onVisibilityChange);
    }
    this.resizeObserver?.disconnect();
    this.intersectionObserver?.disconnect();
    this.mediaQuery?.removeEventListener("change", this.onThemeChange);
  }
}

export function mountScene(
  canvas: HTMLCanvasElement,
  options: SceneEngineOptions = {},
): SceneController {
  const { cast, ...engineOptions } = options;
  return new SceneEngine(canvas, cast, engineOptions);
}

export function parseQueryConfig(search: string): {
  cast?: CharacterCastItem[];
  options: SceneEngineOptions;
} {
  const params = new URLSearchParams(search);
  const options: SceneEngineOptions = {};

  const theme = params.get("theme");
  if (
    theme === "morning" ||
    theme === "day" ||
    theme === "sunset" ||
    theme === "night" ||
    theme === "light" ||
    theme === "dark" ||
    theme === "auto"
  ) {
    options.theme = theme;
  }

  const stage = params.get("style") ?? params.get("shiba") ?? params.get("stage");
  if (
    stage === "skeleton" ||
    stage === "silhouette" ||
    stage === "shaded" ||
    stage === "full"
  ) {
    options.characterStyle = stage;
    options.shibaStyle = stage;
    options.stage = stage;
  }

  const bgStyle = params.get("bg");
  if (bgStyle === "scenic" || bgStyle === "minimal" || bgStyle === "line" || bgStyle === "none") {
    options.bgStyle = bgStyle;
  }

  const background = params.get("background");
  if (background && getBackgroundDefinition(background)) {
    options.background = background;
  }

  const speciesParam = params.get("species") ?? params.get("animal");
  if (speciesParam && getCharacterSpecies(speciesParam)) {
    options.species = speciesParam;
  }

  const activeSpecies = getCharacterSpecies(options.species ?? listCharacterSpecies()[0]?.id ?? "shiba");
  const variantParam = params.get("variant") ?? params.get("coat");
  if (variantParam && activeSpecies && activeSpecies.variants.includes(variantParam)) {
    options.variant = variantParam;
  }

  const timeParam = params.get("time");
  if (timeParam) options.time = timeParam;

  const weatherParam = params.get("weather");
  if (
    weatherParam === "auto" ||
    weatherParam === "clear" ||
    weatherParam === "cloudy" ||
    weatherParam === "rain" ||
    weatherParam === "snow"
  ) {
    options.weather = weatherParam;
  }

  if (params.get("still") === "1" || params.get("still") === "true") options.still = true;
  if (params.get("contain") === "1") options.contain = true;

  let cast: CharacterCastItem[] | undefined;
  const castParam = params.get("cast");
  const all = params.get("all");
  const shibasParam = params.get("shibas");

  if (castParam) {
    const parsed: CharacterCastItem[] = [];
    for (const token of castParam.split(",")) {
      if (parsed.length >= MAX_QUERY_CAST) break;
      const parts = token.trim().toLowerCase().split(":");
      const sp = parts[0];
      const def = getCharacterSpecies(sp);
      if (!def) continue;
      const vr = parts[1] && def.variants.includes(parts[1]) ? parts[1] : def.defaultVariant;
      parsed.push({ species: sp, variant: vr });
    }
    if (parsed.length > 0) {
      const behaviors = ["trot", "sit", "trot", "nap"];
      cast = parsed.map((item, i) => ({
        ...item,
        size: parsed.length === 1 ? 1.0 : 0.94 + (i % 2) * 0.08,
        x: (i + 0.5) / parsed.length,
        lane: parsed.length === 1 ? 0.56 : 0.28 + (i / (parsed.length - 1)) * 0.48,
        facing: i % 2 === 0 ? 1 : -1,
        behavior: behaviors[i % behaviors.length],
      }));
    }
  } else {
    const shibaDef = getCharacterSpecies("shiba");
    const allowedCoats = shibaDef ? shibaDef.variants : [];
    const coats: string[] = [];
    if (all === "1" || all === "true") {
      coats.push(...allowedCoats);
    } else if (shibasParam) {
      for (const raw of shibasParam.split(",")) {
        if (coats.length >= MAX_QUERY_CAST) break;
        const c = raw.trim().toLowerCase();
        if (allowedCoats.includes(c)) coats.push(c);
      }
    }

    if (coats.length > 0) {
      const behaviors = ["trot", "sit", "trot", "nap"];
      cast = coats.map((coat, i) => ({
        species: "shiba",
        variant: coat,
        coat,
        size: coats.length === 1 ? 1.04 : 0.94 + (i % 2) * 0.08,
        x: (i + 0.5) / coats.length,
        lane: coats.length === 1 ? 0.56 : 0.26 + (i / (coats.length - 1)) * 0.5,
        facing: i % 2 === 0 ? 1 : -1,
        behavior: behaviors[i % behaviors.length],
      }));
    }
  }

  return { cast, options };
}
