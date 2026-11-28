import type {
  BackgroundRenderContext,
  BackgroundUpdateContext,
  SceneBackground,
} from "../core/background";
import { clamp, lerpRgb, parseColorCss, type RGB } from "../core/math";
import {
  createPerspectiveGroundSpace,
  depthForZ,
  type DayPhase,
  type SceneLighting,
  type SceneSpace,
  type StagePerch,
} from "../core/scene";
import { sampleSculptGlyph } from "../core/shapeVectors";
import {
  type BackgroundStyle,
  computeSkyAstronomy,
  type GeoLocation,
  resolveTheme,
  resolveTimeInput,
  type ResolvedTheme,
  type SceneTheme,
  type SkyAstronomy,
  TOKYO_LOCATION,
} from "../env/astronomy";
import {
  fetchLocationWeather,
  type LocationWeatherForecast,
  makeManualWeather,
  type WeatherKind,
  type WeatherOption,
  type WeatherSnapshot,
} from "../env/weather";
import type {
  BackgroundSpecV1,
  BackgroundThemeColorsSpec,
  HillCurveSpec,
  ResolvedPaletteRgb,
  RgbTuple,
} from "./types";

const THEME_FADE_SEC = 2.4;

const PRESET_LOCAL_MINUTES: Record<Exclude<ResolvedTheme, "light">, number> = {
  morning: 6 * 60 + 35,
  day: 12 * 60 + 15,
  sunset: 16 * 60 + 20,
  night: 21 * 60,
};

const SKY_BAYER_4X4 = [
  0, 8, 2, 10,
  12, 4, 14, 6,
  3, 11, 1, 9,
  15, 7, 13, 5,
].map((v) => v / 16 - 0.5);

const SKY_WASH_RAMP = " .':;-~=";

interface StarState {
  x: number;
  y: number;
  phase: number;
  bright: number;
}

interface FireflyState {
  x: number;
  y: number;
  phase: number;
  speed: number;
}

interface SpeckState {
  x: number;
  z: number;
  ch: string;
}

interface SnowPatchState {
  x: number;
  z: number;
  age: number;
  holdDur: number;
  meltDur: number;
  ch: string;
}

interface RainRippleState {
  x: number;
  z: number;
  age: number;
  maxAge: number;
}

function toRgb(t: RgbTuple | undefined, fallback: RGB): RGB {
  return t ? { r: t[0], g: t[1], b: t[2] } : fallback;
}

function tintHex(hex: string, tint: RGB, ratio: number): string {
  const c = lerpRgb(parseColorCss(hex), tint, ratio);
  const h = (n: number) => n.toString(16).padStart(2, "0");
  return `#${h(c.r)}${h(c.g)}${h(c.b)}`;
}

function normalizeThemeColors(daySpec: BackgroundThemeColorsSpec, src?: BackgroundThemeColorsSpec, themeKey?: ResolvedTheme): ResolvedPaletteRgb {
  const s = src ?? daySpec;
  const isDerivedNight = !src && themeKey === "night";
  const isDerivedSunset = !src && themeKey === "sunset";

  const baseInk = toRgb(s.monoInk, { r: 28, g: 36, b: 46 });
  let bg = s.background;
  let isDark = s.isDark;
  let monoInk = baseInk;
  if (isDerivedNight) {
    bg = "#0b101b";
    isDark = true;
    monoInk = { r: 224, g: 230, b: 242 };
  } else if (isDerivedSunset) {
    bg = tintHex(daySpec.background, { r: 240, g: 130, b: 78 }, 0.25);
  }

  const skyTop = toRgb(s.skyTop, isDark ? { r: 30, g: 42, b: 72 } : { r: 80, g: 140, b: 200 });
  const skyMid = toRgb(s.skyMid, lerpRgb(skyTop, { r: 140, g: 170, b: 200 }, 0.5));
  const skyHorizon = toRgb(s.skyHorizon, skyMid);

  return {
    isDark,
    background: bg,
    skyTop: isDerivedNight ? lerpRgb(skyTop, { r: 18, g: 26, b: 54 }, 0.55) : skyTop,
    skyMid: isDerivedNight ? lerpRgb(skyMid, { r: 26, g: 40, b: 76 }, 0.55) : skyMid,
    skyHorizon: isDerivedSunset ? lerpRgb(skyHorizon, { r: 240, g: 136, b: 78 }, 0.45) : skyHorizon,
    lightDir: s.lightDir ?? (isDark ? [-0.46, 0.68, 0.56] : [-0.34, 0.78, 0.52]),
    rimColor: toRgb(s.rimColor, isDark ? { r: 174, g: 208, b: 248 } : { r: 255, g: 250, b: 238 }),
    rimStrength: s.rimStrength ?? (isDark ? 0.45 : 0.22),
    monoInk,
    monoMid: toRgb(s.monoMid, lerpRgb(monoInk, skyTop, 0.45)),
    monoMuted: toRgb(s.monoMuted, lerpRgb(monoInk, skyMid, 0.65)),
    monoAccent: toRgb(s.monoAccent, { r: 200, g: 120, b: 64 }),
    cloudLight: toRgb(s.cloudLight, { r: 200, g: 215, b: 228 }),
    cloudShade: toRgb(s.cloudShade, { r: 120, g: 150, b: 184 }),
    celestial: toRgb(s.celestial, isDark ? { r: 244, g: 242, b: 222 } : { r: 234, g: 188, b: 72 }),
    celestialGlow: toRgb(s.celestialGlow, { r: 190, g: 180, b: 140 }),
    accentFar: toRgb(s.accentFar, { r: 128, g: 166, b: 188 }),
    accentNear: toRgb(s.accentNear, { r: 104, g: 148, b: 114 }),
    ground: toRgb(s.ground, { r: 144, g: 164, b: 138 }),
    mote: toRgb(s.mote, { r: 228, g: 196, b: 140 }),
    shadow: toRgb(s.shadow, isDark ? { r: 4, g: 6, b: 12 } : { r: 134, g: 148, b: 138 }),
    ball: toRgb(s.ball, isDark ? { r: 236, g: 166, b: 92 } : { r: 192, g: 76, b: 52 }),
  };
}

function blendPalettes(a: ResolvedPaletteRgb, b: ResolvedPaletteRgb, rawT: number): ResolvedPaletteRgb {
  const t = clamp(rawT, 0, 1);
  if (t <= 0) return a;
  if (t >= 1) return b;
  const bg = lerpRgb(parseColorCss(a.background), parseColorCss(b.background), t);
  return {
    isDark: t < 0.5 ? a.isDark : b.isDark,
    background: `rgb(${bg.r},${bg.g},${bg.b})`,
    skyTop: lerpRgb(a.skyTop, b.skyTop, t),
    skyMid: lerpRgb(a.skyMid, b.skyMid, t),
    skyHorizon: lerpRgb(a.skyHorizon, b.skyHorizon, t),
    lightDir: [
      a.lightDir[0] + (b.lightDir[0] - a.lightDir[0]) * t,
      a.lightDir[1] + (b.lightDir[1] - a.lightDir[1]) * t,
      a.lightDir[2] + (b.lightDir[2] - a.lightDir[2]) * t,
    ],
    rimColor: lerpRgb(a.rimColor, b.rimColor, t),
    rimStrength: a.rimStrength + (b.rimStrength - a.rimStrength) * t,
    monoInk: lerpRgb(a.monoInk, b.monoInk, t),
    monoMid: lerpRgb(a.monoMid, b.monoMid, t),
    monoMuted: lerpRgb(a.monoMuted, b.monoMuted, t),
    monoAccent: lerpRgb(a.monoAccent, b.monoAccent, t),
    cloudLight: lerpRgb(a.cloudLight, b.cloudLight, t),
    cloudShade: lerpRgb(a.cloudShade, b.cloudShade, t),
    celestial: lerpRgb(a.celestial, b.celestial, t),
    celestialGlow: lerpRgb(a.celestialGlow, b.celestialGlow, t),
    accentFar: lerpRgb(a.accentFar, b.accentFar, t),
    accentNear: lerpRgb(a.accentNear, b.accentNear, t),
    ground: lerpRgb(a.ground, b.ground, t),
    mote: lerpRgb(a.mote, b.mote, t),
    shadow: lerpRgb(a.shadow, b.shadow, t),
    ball: lerpRgb(a.ball, b.ball, t),
  };
}

function hashCell(x: number, y: number): number {
  let h = Math.imul(x + 1, 374761393) + Math.imul(y + 1, 668265263);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

function cloudDensity(nx: number, ny: number, t: number, stretchX: number): number {
  const x1 = nx * stretchX - t * 0.014;
  const y1 = ny * 4.4;
  const n1 = Math.sin(x1 * 1.9 + Math.cos(y1 * 1.25)) * Math.cos(y1 * 1.45 - x1 * 0.6);
  const n2 = Math.sin(x1 * 4.3 + y1 * 2.1 + 1.4) * 0.45;
  const n3 = Math.cos(x1 * 8.1 - y1 * 3.8 + 0.7) * 0.2;
  return (n1 + n2 + n3) * 0.48 + 0.38;
}

function sampleSkyWashGlyph(density: number, col: number, row: number): string {
  const bayer = SKY_BAYER_4X4[((row & 3) << 2) | (col & 3)];
  const h = (((col * 73856093) ^ (row * 19349663)) & 15) / 16 - 0.5;
  const maxIdx = SKY_WASH_RAMP.length - 1;
  const idx = Math.round(density * maxIdx + bayer * 0.68 + h * 0.42);
  if (idx <= 0) return " ";
  return idx >= maxIdx ? SKY_WASH_RAMP[maxIdx] : SKY_WASH_RAMP[idx];
}

function sampleSkyRowColor(pal: ResolvedPaletteRgb, ny: number): RGB {
  if (ny < 0.5) return lerpRgb(pal.skyTop, pal.skyMid, ny * 2);
  return lerpRgb(pal.skyMid, pal.skyHorizon, (ny - 0.5) * 2);
}

function resolveColorSlot(pal: ResolvedPaletteRgb, slot?: string): RGB {
  switch (slot) {
    case "skyTop":
      return pal.skyTop;
    case "skyMid":
      return pal.skyMid;
    case "skyHorizon":
      return pal.skyHorizon;
    case "monoInk":
      return pal.monoInk;
    case "monoMid":
      return pal.monoMid;
    case "monoMuted":
      return pal.monoMuted;
    case "monoAccent":
      return pal.monoAccent;
    case "cloudLight":
      return pal.cloudLight;
    case "cloudShade":
      return pal.cloudShade;
    case "celestial":
      return pal.celestial;
    case "celestialGlow":
      return pal.celestialGlow;
    case "accentFar":
      return pal.accentFar;
    case "accentNear":
      return pal.accentNear;
    case "ground":
      return pal.ground;
    case "mote":
      return pal.mote;
    default:
      return pal.ground;
  }
}

export interface DataBackgroundOptions {
  theme?: SceneTheme;
  time?: Date | string | number;
  location?: GeoLocation;
  weather?: WeatherOption;
  bgStyle?: BackgroundStyle;
  environment?: boolean;
  still?: boolean;
}

export class DataSceneBackground implements SceneBackground {
  readonly spec: BackgroundSpecV1;
  readonly id: string;

  private readonly space: SceneSpace;
  private readonly palettes: Record<ResolvedTheme, ResolvedPaletteRgb>;
  private location: GeoLocation;
  private fixedTime: Date | null = null;
  private astronomy: SkyAstronomy;
  private lastAstroRefreshMs = 0;

  private weatherOption: WeatherOption;
  private liveForecast: LocationWeatherForecast | null = null;
  private weatherSnapshot: WeatherSnapshot;

  private themeOption: SceneTheme;
  private resolvedTheme: ResolvedTheme;
  private fadeFromTheme: ResolvedTheme;
  private fadeToTheme: ResolvedTheme;
  private fadeFromPalette: ResolvedPaletteRgb;
  private fadeToPalette: ResolvedPaletteRgb;
  private activePalette: ResolvedPaletteRgb;
  private fadeProgress = 1;
  private easedFade = 1;

  private bgStyle: BackgroundStyle;
  private still: boolean;
  private destroyed = false;

  private stars: StarState[] = [];
  private fireflies: FireflyState[] = [];
  private specks: SpeckState[] = [];
  private snowPatches: SnowPatchState[] = [];
  private snowSpawnTimer = 0.15;
  private rainRipples: RainRippleState[] = [];
  private rippleSpawnTimer = 0.2;
  private shootTimer = 4.5;
  private shootX = 0.72;
  private shootY = 0.08;
  private shootLife = -1;

  constructor(
    spec: BackgroundSpecV1,
    options: DataBackgroundOptions = {},
    rng: () => number = () => 0.5,
  ) {
    this.spec = spec;
    this.id = spec.id;
    const w = spec.space.water;
    this.space = createPerspectiveGroundSpace({
      kind: spec.space.kind,
      horizonY: spec.space.horizonY,
      floorBottomY: spec.space.floorBottomY,
      perspectivePow: spec.space.perspPow,
      scaleRange: spec.space.scaleRange,
      waterZone: w
        ? {
            mode: w.mode,
            surfaceY: w.surfaceY,
            shoreZ: w.shoreZ ?? 0.44,
            shoreWaveAmp: w.shoreWaveAmp ?? 0.04,
            shoreWaveFreq: w.shoreWaveFreq,
            depthRange: w.depthRange ?? [0.6, 0.9],
          }
        : undefined,
      perches: spec.space.perches?.map(
        (p): StagePerch => ({
          id: p.id,
          x: p.x,
          z: p.z,
          y: p.y,
          width: p.width ?? 0.08,
          kinds: p.kinds ?? ["any"],
        }),
      ),
    });

    const daySpec = spec.themes.day;
    this.palettes = {
      morning: normalizeThemeColors(daySpec, spec.themes.morning, "morning"),
      day: normalizeThemeColors(daySpec, daySpec, "day"),
      sunset: normalizeThemeColors(daySpec, spec.themes.sunset, "sunset"),
      night: normalizeThemeColors(daySpec, spec.themes.night, "night"),
      light: normalizeThemeColors(daySpec, spec.themes.light, "light"),
    };

    const astroCfg = spec.astronomy;
    this.location = options.location ?? {
      lat: astroCfg?.defaultLat ?? TOKYO_LOCATION.lat,
      lon: astroCfg?.defaultLon ?? TOKYO_LOCATION.lon,
      tzOffsetMin: astroCfg?.defaultTzOffsetMin ?? TOKYO_LOCATION.tzOffsetMin,
      label: astroCfg?.locationLabel ?? TOKYO_LOCATION.label,
    };

    this.fixedTime =
      options.time !== undefined ? resolveTimeInput(options.time, this.location) : null;
    this.themeOption = options.theme ?? spec.defaultTheme ?? "auto";
    this.weatherOption = options.weather ?? spec.weather?.default ?? "clear";
    this.weatherSnapshot =
      this.weatherOption === "auto"
        ? makeManualWeather("clear", "fallback")
        : makeManualWeather(this.weatherOption, "manual");
    this.still = options.still ?? false;
    const envEnabled = options.environment ?? true;
    this.bgStyle = options.bgStyle ?? (envEnabled ? "scenic" : "none");

    this.astronomy = computeSkyAstronomy(new Date(), this.location);
    this.resolvedTheme = resolveTheme(
      !astroCfg?.enabled && this.themeOption === "auto" ? "day" : this.themeOption,
    );
    this.fadeFromTheme = this.resolvedTheme;
    this.fadeToTheme = this.resolvedTheme;
    this.activePalette = this.palettes[this.resolvedTheme];
    this.fadeFromPalette = this.activePalette;
    this.fadeToPalette = this.activePalette;
    this.syncAstronomyAndTheme(true, true);

    for (let i = 0; i < 42; i++) {
      this.stars.push({
        x: rng(),
        y: rng() * 0.44,
        phase: rng() * Math.PI * 2,
        bright: 0.35 + rng() * 0.65,
      });
    }
    for (let i = 0; i < 24; i++) {
      this.fireflies.push({
        x: 0.06 + rng() * 0.88,
        y: 0.25 + rng() * 0.58,
        phase: rng() * Math.PI * 2,
        speed: 0.4 + rng() * 0.65,
      });
    }
    for (let i = 0; i < 28; i++) {
      this.specks.push({
        x: 0.04 + rng() * 0.92,
        z: 0.04 + rng() * 0.92,
        ch: rng() > 0.35 ? "." : ",",
      });
    }

    if (spec.weather?.enabled && this.weatherOption === "auto" && typeof fetch === "function") {
      void this.refreshWeather();
    }
  }

  getDayPhase(): DayPhase {
    return this.resolvedTheme === "light"
      ? this.astronomy.autoTheme
      : this.resolvedTheme;
  }

  getSpace(): SceneSpace {
    return this.space;
  }

  getLighting(): SceneLighting {
    const pal = this.activePalette;
    const lightDir =
      this.spec.astronomy?.enabled && this.resolvedTheme !== "light"
        ? this.astronomy.lightDir
        : pal.lightDir;
    return {
      isDark: pal.isDark,
      background: pal.background,
      lightDir,
      rimColor: pal.rimColor,
      rimStrength: pal.rimStrength,
      monoInk: pal.monoInk,
      monoMid: pal.monoMid,
      monoMuted: pal.monoMuted,
      monoAccent: pal.monoAccent,
      shadow: pal.shadow,
      ball: pal.ball,
      themeId: this.resolvedTheme,
      themeBlend: {
        from: this.fadeFromTheme,
        to: this.fadeToTheme,
        t: this.easedFade,
      },
    };
  }

  private transitionToTheme(
    nextTheme: ResolvedTheme,
    immediate = false,
    onDayPhaseTransition?: (prev: DayPhase, next: DayPhase) => void,
  ): void {
    const prevTheme = this.resolvedTheme;
    const prevPhase = this.getDayPhase();
    this.resolvedTheme = nextTheme;
    const targetPal = this.palettes[nextTheme];

    if (immediate || this.still) {
      this.fadeFromTheme = nextTheme;
      this.fadeToTheme = nextTheme;
      this.fadeFromPalette = targetPal;
      this.fadeToPalette = targetPal;
      this.activePalette = targetPal;
      this.fadeProgress = 1;
      this.easedFade = 1;
      return;
    }
    if (prevTheme === nextTheme) return;

    this.fadeFromTheme = prevTheme;
    this.fadeToTheme = nextTheme;
    this.fadeFromPalette = this.activePalette;
    this.fadeToPalette = targetPal;
    this.fadeProgress = 0;
    this.easedFade = 0;

    const nextPhase = this.getDayPhase();
    if (prevPhase !== nextPhase && onDayPhaseTransition) {
      onDayPhaseTransition(prevPhase, nextPhase);
    }
  }

  syncAstronomyAndTheme(
    force = false,
    immediate = false,
    onDayPhaseTransition?: (prev: DayPhase, next: DayPhase) => void,
  ): void {
    const nowMs = Date.now();
    if (!force && (this.fixedTime !== null || nowMs - this.lastAstroRefreshMs < 2000)) {
      return;
    }
    this.lastAstroRefreshMs = nowMs;

    let targetDate: Date;
    if (this.fixedTime !== null) {
      targetDate = this.fixedTime;
    } else if (this.themeOption === "auto" || this.themeOption === "light") {
      targetDate = new Date(nowMs);
    } else {
      const presetKey = this.themeOption === "dark" ? "night" : this.themeOption;
      targetDate = resolveTimeInput(
        PRESET_LOCAL_MINUTES[presetKey],
        this.location,
        new Date(nowMs),
      );
    }

    this.astronomy = computeSkyAstronomy(targetDate, this.location);
    const nextTheme: ResolvedTheme =
      this.themeOption === "auto"
        ? this.spec.astronomy?.enabled
          ? this.astronomy.autoTheme
          : resolveTheme("auto")
        : resolveTheme(this.themeOption);
    this.transitionToTheme(nextTheme, immediate, onDayPhaseTransition);
    this.syncWeatherSnapshot();
  }

  private syncWeatherSnapshot(): void {
    if (!this.spec.weather?.enabled) {
      this.weatherSnapshot = makeManualWeather("clear", "manual");
      return;
    }
    if (this.weatherOption !== "auto") {
      this.weatherSnapshot = makeManualWeather(this.weatherOption, "manual");
      return;
    }
    if (!this.liveForecast) {
      this.weatherSnapshot = makeManualWeather("clear", "fallback");
      return;
    }
    if (this.fixedTime !== null) {
      const hr = this.astronomy.localHours;
      this.weatherSnapshot = this.liveForecast.hourly[hr] ?? this.liveForecast.current;
    } else {
      this.weatherSnapshot = this.liveForecast.current;
    }
  }

  setTheme(theme: SceneTheme): void {
    this.themeOption = theme;
    if (theme !== "auto" && theme !== "light") this.fixedTime = null;
    this.syncAstronomyAndTheme(true);
  }

  onSystemThemeChange(): boolean {
    if (this.themeOption === "auto") {
      this.syncAstronomyAndTheme(true);
      return true;
    }
    return false;
  }

  setTime(time: Date | string | number | null): void {
    this.fixedTime =
      time === null
        ? null
        : resolveTimeInput(time, this.location, this.fixedTime ?? new Date());
    if (this.themeOption !== "light") this.themeOption = "auto";
    this.syncAstronomyAndTheme(true);
  }

  getAstronomy(): SkyAstronomy {
    return this.astronomy;
  }

  setWeather(weather: WeatherOption): void {
    this.weatherOption = weather;
    this.syncWeatherSnapshot();
    if (
      this.spec.weather?.enabled &&
      weather === "auto" &&
      !this.liveForecast &&
      typeof fetch === "function"
    ) {
      void this.refreshWeather();
    }
  }

  getWeather(): WeatherSnapshot {
    return this.weatherSnapshot;
  }

  async refreshWeather(): Promise<WeatherSnapshot> {
    if (!this.spec.weather?.enabled) return this.weatherSnapshot;
    try {
      const forecast = await fetchLocationWeather(this.location);
      if (!this.destroyed) {
        this.liveForecast = forecast;
        this.syncWeatherSnapshot();
      }
    } catch {
      // Offline / blocked network fallback
    }
    return this.weatherSnapshot;
  }

  setBgStyle(style: BackgroundStyle): void {
    this.bgStyle = style;
  }

  getBgStyle(): BackgroundStyle {
    return this.bgStyle;
  }

  update(ctx: BackgroundUpdateContext): void {
    this.still = ctx.still;
    this.syncAstronomyAndTheme(false, false, ctx.onDayPhaseTransition);

    if (ctx.dt > 0) {
      if (this.fadeProgress < 1) {
        this.fadeProgress = Math.min(1, this.fadeProgress + ctx.dt / THEME_FADE_SEC);
        const t = this.fadeProgress;
        this.easedFade = t * t * (3 - 2 * t);
        this.activePalette = blendPalettes(
          this.fadeFromPalette,
          this.fadeToPalette,
          this.easedFade,
        );
        if (this.fadeProgress >= 1) {
          this.activePalette = this.fadeToPalette;
          this.fadeFromPalette = this.fadeToPalette;
          this.fadeFromTheme = this.fadeToTheme;
          this.easedFade = 1;
        }
      }

      const wKind: WeatherKind = this.weatherSnapshot.kind;
      if (this.shootLife >= 0) {
        this.shootLife += ctx.dt;
        if (this.shootLife > 0.85) {
          this.shootLife = -1;
          this.shootTimer = 9.0 + ctx.rng() * 10.0;
        }
      } else {
        this.shootTimer -= ctx.dt;
        if (this.shootTimer <= 0) {
          this.shootX = 0.28 + ctx.rng() * 0.56;
          this.shootY = 0.04 + ctx.rng() * 0.18;
          this.shootLife = 0;
        }
      }

      if (this.spec.weather?.enabled) {
        if (wKind === "snow") {
          this.snowSpawnTimer -= ctx.dt;
          if (this.snowSpawnTimer <= 0 && this.snowPatches.length < 68) {
            this.snowSpawnTimer = 0.16 + ctx.rng() * 0.22;
            this.snowPatches.push({
              x: 0.03 + ctx.rng() * 0.94,
              z: 0.04 + ctx.rng() * 0.92,
              age: 0,
              holdDur: 4.0 + ctx.rng() * 4.2,
              meltDur: 2.5 + ctx.rng() * 2.2,
              ch: ctx.rng() > 0.55 ? "*" : ctx.rng() > 0.25 ? "+" : "o",
            });
          }
        }
        const meltRate = wKind === "rain" ? 2.2 : wKind === "clear" ? 1.35 : 1.0;
        for (let i = this.snowPatches.length - 1; i >= 0; i--) {
          const p = this.snowPatches[i];
          p.age += ctx.dt * (p.age >= p.holdDur ? meltRate : wKind === "snow" ? 1.0 : 1.4);
          if (p.age >= p.holdDur + p.meltDur) this.snowPatches.splice(i, 1);
        }

        if (wKind === "rain") {
          this.rippleSpawnTimer -= ctx.dt;
          if (this.rippleSpawnTimer <= 0 && this.rainRipples.length < 10) {
            this.rippleSpawnTimer = 0.22 + ctx.rng() * 0.34;
            this.rainRipples.push({
              x: 0.05 + ctx.rng() * 0.9,
              z: 0.08 + ctx.rng() * 0.86,
              age: 0,
              maxAge: 0.48 + ctx.rng() * 0.22,
            });
          }
        }
        for (let i = this.rainRipples.length - 1; i >= 0; i--) {
          const r = this.rainRipples[i];
          r.age += ctx.dt;
          if (r.age >= r.maxAge) this.rainRipples.splice(i, 1);
        }
      }
    }
  }

  render(ctx: BackgroundRenderContext): void {
    if (this.bgStyle === "none") return;

    const { writeCell, viewport, elapsed } = ctx;
    const { cols, rows } = viewport;
    const theme = this.resolvedTheme;
    const pal = this.activePalette;
    const astro = this.astronomy;
    const weather = this.weatherSnapshot;
    const horizonY = this.space.horizonY;
    const horizonRow = Math.max(4, Math.min(rows - 4, Math.round(rows * horizonY)));
    const aspect = (cols * 0.58) / Math.max(1, rows);

    if (this.bgStyle === "minimal") {
      if (this.spec.layers.length > 0 && theme !== "light") {
        for (let row = 0; row < horizonRow; row++) {
          const ny = row / Math.max(1, horizonRow - 1);
          const rowRgb = sampleSkyRowColor(pal, ny);
          const d =
            theme === "day"
              ? (1 - ny) * 0.24
              : theme === "sunset"
                ? ny * 0.3
                : theme === "morning"
                  ? ny > 0.55
                    ? (ny - 0.55) * 0.55
                    : (0.55 - ny) * 0.28
                  : ny * 0.14;
          if (d < 0.04) continue;
          for (let col = 0; col < cols; col++) {
            const ch = sampleSkyWashGlyph(d, col, row);
            if (ch !== " ") writeCell(col, row, ch, rowRgb.r, rowRgb.g, rowRgb.b, 99.5);
          }
        }
      }
      const hc = pal.ground;
      for (let col = 2; col < cols - 2; col += 3) {
        writeCell(col, horizonRow, "-", hc.r, hc.g, hc.b, 97);
      }
      if (this.spec.layers.length > 0) {
        for (const sp of this.specks) {
          const col = Math.floor(sp.x * cols);
          const row = Math.floor((horizonY + sp.z * (0.88 - horizonY)) * rows);
          writeCell(col, row, sp.ch, hc.r, hc.g, hc.b, 96);
        }
      }
      return;
    }

    if (this.bgStyle === "line") {
      if (this.spec.layers.length === 0) {
        const c = pal.monoMuted;
        for (let col = 2; col < cols - 2; col += 3) {
          writeCell(col, horizonRow, "-", c.r, c.g, c.b, 97);
        }
        return;
      }
      const ink = pal.monoMuted;
      const mid = pal.monoMid;
      const drawWireBody = (cx: number, cy: number, rad: number, isMoon: boolean) => {
        const minC = Math.max(1, Math.floor((cx - (rad + 0.02) / aspect) * cols));
        const maxC = Math.min(cols - 2, Math.ceil((cx + (rad + 0.02) / aspect) * cols));
        const minR = Math.max(1, Math.floor((cy - rad - 0.02) * rows));
        const maxR = Math.min(horizonRow - 1, Math.ceil((cy + rad + 0.02) * rows));
        const ringHalf = 0.55 / Math.max(12, rows);
        const elong = astro.moonPhase * Math.PI * 2;
        for (let row = minR; row <= maxR; row++) {
          const dy = (row + 0.5) / rows - cy;
          for (let col = minC; col <= maxC; col++) {
            const dx = ((col + 0.5) / cols - cx) * aspect;
            const dist = Math.hypot(dx, dy);
            if (Math.abs(dist - rad) > ringHalf) continue;
            if (isMoon) {
              const nx = dx / rad;
              const nz = Math.sqrt(Math.max(0, 1 - nx * nx));
              if (nx * Math.sin(elong) - nz * Math.cos(elong) < -0.15) continue;
            }
            const ang = Math.atan2(dy, dx);
            const ch = Math.abs(Math.sin(ang)) > 0.72 ? "-" : Math.cos(ang) > 0 ? ")" : "(";
            writeCell(col, row, ch, mid.r, mid.g, mid.b, 95);
          }
        }
      };
      if (theme !== "light" && this.spec.astronomy?.enabled) {
        if (astro.sun.visible && astro.sun.altitudeDeg > -3) {
          drawWireBody(astro.sun.screenX, astro.sun.skyY * horizonY, 0.064, false);
        }
        if (astro.moon.visible && astro.moon.altitudeDeg > 0) {
          drawWireBody(astro.moon.screenX, astro.moon.skyY * horizonY, 0.05, true);
        }
      }
      for (let col = 0; col < cols; col++) {
        if (col % 2 === 0) writeCell(col, horizonRow, "-", ink.r, ink.g, ink.b, 96);
      }
      return;
    }

    // Scenic layer stack
    for (const layer of this.spec.layers) {
      switch (layer.type) {
        case "sky_gradient": {
          const hasCloudsLayer = this.spec.layers.some((l) => l.type === "clouds");
          if (hasCloudsLayer) break; // clouds layer renders unified sky + clouds
          for (let row = 0; row < horizonRow; row++) {
            const ny = row / Math.max(1, horizonRow - 1);
            const rowRgb = sampleSkyRowColor(pal, ny);
            const d = lerpRgbDensity(
              layer.densityTop ?? 0.45,
              layer.densityBottom ?? 0.12,
              ny,
              layer.useTimeCurves ? theme : undefined,
            );
            if (d < 0.03) continue;
            for (let col = 0; col < cols; col++) {
              const ch = sampleSkyWashGlyph(d, col, row);
              if (ch !== " ") writeCell(col, row, ch, rowRgb.r, rowRgb.g, rowRgb.b, 99.5);
            }
          }
          break;
        }

        case "stars": {
          const allowed = !layer.themes || layer.themes.includes(theme);
          if (!allowed && astro.nightFactor <= 0.2) break;
          const count = Math.min(this.stars.length, layer.count ?? 42);
          const starVis =
            theme === "night"
              ? Math.max(0.75, astro.nightFactor)
              : Math.max(0.32, astro.nightFactor);
          const limit = Math.round(count * starVis);
          for (let i = 0; i < limit; i++) {
            const st = this.stars[i];
            if (theme === "sunset" && st.y > 0.24) continue;
            const col = Math.floor(st.x * cols);
            const row = Math.floor(st.y * rows);
            if (row >= horizonRow - 1) continue;
            const tw = 0.5 + 0.5 * Math.sin(elapsed * (0.65 + st.bright * 0.45) + st.phase);
            const ch =
              tw * st.bright > 0.8
                ? "*"
                : tw * st.bright > 0.55
                  ? "+"
                  : tw * st.bright > 0.28
                    ? "."
                    : "'";
            const sc = pal.celestial;
            const dim = (0.45 + 0.55 * tw) * (theme === "night" ? 1 : 0.72);
            writeCell(
              col,
              row,
              ch,
              Math.round(sc.r * dim),
              Math.round(sc.g * dim),
              Math.round(sc.b * dim),
              96,
            );
          }
          if (layer.shootingStar !== false && theme === "night" && this.shootLife >= 0) {
            const t = this.shootLife / 0.85;
            const headX = this.shootX - t * 0.22;
            const headY = this.shootY + t * 0.14;
            const c = pal.celestial;
            const glyphs = ["*", "-", "~", "."];
            for (let k = 0; k < glyphs.length; k++) {
              const col = Math.round((headX + k * 0.016) * cols);
              const row = Math.round((headY - k * 0.01) * rows);
              if (row >= 0 && row < horizonRow - 2) {
                writeCell(col, row, glyphs[k], c.r, c.g, c.b, 94);
              }
            }
          }
          break;
        }

        case "celestial": {
          if (theme === "light") break;
          if (layer.sun !== false && (layer.fixedSun || (astro.sun.visible && astro.sun.altitudeDeg > -4.5))) {
            const cx = layer.fixedSun ? layer.fixedSun[0] : astro.sun.screenX;
            const cy = layer.fixedSun ? layer.fixedSun[1] : astro.sun.skyY * horizonY;
            const lowSun = Math.max(0, Math.min(1, 1 - astro.sun.altitudeDeg / 18));
            const rad = 0.048 + lowSun * 0.032;
            const glowR = rad * (1.85 + lowSun * 0.65);
            const minCol = Math.max(0, Math.floor((cx - glowR / aspect) * cols));
            const maxCol = Math.min(cols - 1, Math.ceil((cx + glowR / aspect) * cols));
            const minRow = Math.max(0, Math.floor((cy - glowR) * rows));
            const maxRow = Math.min(horizonRow - 1, Math.ceil((cy + glowR) * rows));
            for (let row = minRow; row <= maxRow; row++) {
              const dy = (row + 0.5) / rows - cy;
              for (let col = minCol; col <= maxCol; col++) {
                const dx = ((col + 0.5) / cols - cx) * aspect;
                const dist = Math.hypot(dx, dy);
                if (dist > glowR) continue;
                if (dist < rad) {
                  const core = 1 - dist / rad;
                  const ch = core > 0.55 ? "@" : core > 0.25 ? "8" : "o";
                  writeCell(col, row, ch, pal.celestial.r, pal.celestial.g, pal.celestial.b, 95);
                } else {
                  const halo = 1 - (dist - rad) / (glowR - rad);
                  if (halo > (theme === "day" ? 0.36 : 0.18)) {
                    const ch = halo > 0.62 ? ":" : halo > 0.36 ? "." : "'";
                    writeCell(col, row, ch, pal.celestialGlow.r, pal.celestialGlow.g, pal.celestialGlow.b, 97.5);
                  }
                }
              }
            }
          }
          if (layer.moon !== false && (layer.fixedMoon || (astro.moon.visible && astro.moon.altitudeDeg > -2.5))) {
            const cx = layer.fixedMoon ? layer.fixedMoon[0] : astro.moon.screenX;
            const cy = layer.fixedMoon ? layer.fixedMoon[1] : astro.moon.skyY * horizonY;
            const isDayMoon = theme === "day" || theme === "morning";
            const rad = isDayMoon ? 0.044 : 0.056;
            const glowR = isDayMoon ? rad * 1.15 : rad * 2.1;
            const elong = astro.moonPhase * Math.PI * 2;
            const sunX = Math.sin(elong);
            const sunZ = -Math.cos(elong);
            const minCol = Math.max(0, Math.floor((cx - glowR / aspect) * cols));
            const maxCol = Math.min(cols - 1, Math.ceil((cx + glowR / aspect) * cols));
            const minRow = Math.max(0, Math.floor((cy - glowR) * rows));
            const maxRow = Math.min(horizonRow - 1, Math.ceil((cy + glowR) * rows));
            const moonLitCol =
              theme === "night"
                ? pal.celestial
                : theme === "sunset"
                  ? { r: 244, g: 232, b: 214 }
                  : pal.cloudShade;
            const moonGlowCol = theme === "night" ? pal.celestialGlow : pal.skyMid;
            for (let row = minRow; row <= maxRow; row++) {
              const dy = (row + 0.5) / rows - cy;
              for (let col = minCol; col <= maxCol; col++) {
                const dx = ((col + 0.5) / cols - cx) * aspect;
                const dist = Math.hypot(dx, dy);
                if (dist > glowR) continue;
                if (dist <= rad) {
                  const sx = dx / rad;
                  const sy = dy / rad;
                  const sz = Math.sqrt(Math.max(0, 1 - sx * sx - sy * sy));
                  const lit = sx * sunX + sz * sunZ;
                  if (lit > 0.04) {
                    const ch = isDayMoon
                      ? lit > 0.55
                        ? "o"
                        : ":"
                      : lit > 0.62
                        ? "@"
                        : lit > 0.34
                          ? "8"
                          : lit > 0.16
                            ? "S"
                            : "o";
                    writeCell(col, row, ch, moonLitCol.r, moonLitCol.g, moonLitCol.b, 95);
                  } else if (!isDayMoon && theme === "night" && dist > rad * 0.78 && (col + row) % 2 === 0) {
                    writeCell(col, row, ".", moonGlowCol.r, moonGlowCol.g, moonGlowCol.b, 97.5);
                  }
                } else if (!isDayMoon && astro.moonIllumination > 0.12 && (col + row) % 2 === 0) {
                  const g = Math.max(0, 1 - (dist - rad) / (glowR - rad)) * (0.4 + 0.6 * astro.moonIllumination);
                  if (g > 0.28) {
                    writeCell(col, row, g > 0.58 ? ":" : ".", moonGlowCol.r, moonGlowCol.g, moonGlowCol.b, 97.5);
                  }
                }
              }
            }
          }
          break;
        }

        case "clouds": {
          const cloudStretch =
            layer.stretch ?? (theme === "sunset" || theme === "morning" ? 1.55 : 2.2);
          const baseThreshold =
            (theme === "day" ? 0.46 : theme === "sunset" ? 0.53 : theme === "morning" ? 0.54 : 0.68) +
            (layer.thresholdOffset ?? 0);
          const weatherCloudShift =
            weather.kind === "rain"
              ? -0.22
              : weather.kind === "cloudy"
                ? -0.17
                : weather.kind === "snow"
                  ? -0.15
                  : (0.25 - weather.cloudCover) * 0.12;
          const cloudThreshold = clamp(baseThreshold + weatherCloudShift, 0.24, 0.76);
          const cloudRamp: RGB[] = [
            lerpRgb(pal.cloudShade, pal.cloudLight, 0.0),
            lerpRgb(pal.cloudShade, pal.cloudLight, 0.25),
            lerpRgb(pal.cloudShade, pal.cloudLight, 0.5),
            lerpRgb(pal.cloudShade, pal.cloudLight, 0.75),
            lerpRgb(pal.cloudShade, pal.cloudLight, 1.0),
          ];
          const carveBrightClouds =
            (theme === "day" || theme === "morning") && weather.kind === "clear";
          const hasSkyLayer = this.spec.layers.some((l) => l.type === "sky_gradient");

          for (let row = 0; row < horizonRow; row++) {
            const ny = row / Math.max(1, horizonRow - 1);
            const bandMask = Math.sin(Math.min(1, ny * 1.12) * Math.PI);
            const rowSkyRgb = sampleSkyRowColor(pal, ny);
            let skyDensity = 0;
            if (hasSkyLayer) {
              if (theme === "day") skyDensity = 0.66 * Math.pow(1 - ny, 0.72) + 0.08;
              else if (theme === "morning") {
                skyDensity =
                  ny < 0.45
                    ? 0.46 * (1 - ny * 1.35) + 0.08
                    : 0.12 + Math.pow((ny - 0.45) / 0.55, 1.15) * 0.48;
              } else if (theme === "sunset") skyDensity = 0.08 + Math.pow(ny, 1.35) * 0.72;
              else if (theme === "night") {
                skyDensity = ny > 0.45 ? Math.pow((ny - 0.45) / 0.55, 1.35) * 0.3 : 0;
              }
              if (weather.kind === "rain" || weather.kind === "cloudy") skyDensity *= 0.65;
            }

            for (let col = 0; col < cols; col++) {
              const nx = col / cols;
              const inCloudBand = bandMask >= 0.14 || weather.kind !== "clear";
              const rawCloud = inCloudBand
                ? cloudDensity(nx, ny, elapsed, cloudStretch) * (0.62 + 0.38 * Math.max(0.2, bandMask))
                : 0;

              if (rawCloud > cloudThreshold) {
                const strength = Math.min(1, (rawCloud - cloudThreshold) / (1 - cloudThreshold));
                if (carveBrightClouds) {
                  const isUnderside = ny > 0.44 || strength < 0.42;
                  if (isUnderside) {
                    const rimWeight =
                      strength < 0.42 ? 0.24 + (0.42 - strength) * 0.5 : (ny - 0.38) * 0.65;
                    const ch = sampleSculptGlyph(Math.min(0.46, rimWeight), col, row);
                    if (ch !== " ") {
                      const cc = cloudRamp[ny > 0.55 ? 0 : 1];
                      writeCell(col, row, ch, cc.r, cc.g, cc.b, 97);
                    }
                  }
                  continue;
                } else {
                  const litBias =
                    weather.kind === "rain"
                      ? strength * 0.22
                      : theme === "sunset"
                        ? ny * 0.68 + strength * 0.45
                        : (1 - ny) * 0.55 + strength * 0.55;
                  const toneIdx = clamp(Math.round(litBias * 4), 0, 4);
                  const colRgb = cloudRamp[toneIdx];
                  const maxWeight =
                    weather.kind === "rain"
                      ? 0.54
                      : weather.kind === "cloudy"
                        ? 0.46
                        : theme === "sunset"
                          ? 0.66
                          : theme === "light"
                            ? 0.34
                            : 0.36;
                  const ch = sampleSculptGlyph(strength * maxWeight, col, row);
                  if (ch !== " ") {
                    writeCell(col, row, ch, colRgb.r, colRgb.g, colRgb.b, 97);
                    continue;
                  }
                }
              }
              if (skyDensity > 0.03) {
                const ch = sampleSkyWashGlyph(skyDensity, col, row);
                if (ch !== " ") {
                  writeCell(col, row, ch, rowSkyRgb.r, rowSkyRgb.g, rowRgbOr(rowSkyRgb), 99.5);
                }
              }
            }
          }
          break;
        }

        case "hills": {
          const evalHill = (c: HillCurveSpec, nx: number) =>
            Math.sin(nx * c.freq1 + c.phase1) * c.amp1 +
            Math.cos(nx * c.freq2 + c.phase2) * c.amp2 +
            c.base;
          const crest = layer.crestGlyphs ?? ["^", "~"];
          const fillFar = layer.fillFar ?? ".";
          const fillNear = layer.fillNear ?? [":", ";"];
          for (let col = 0; col < cols; col++) {
            const nx = col / cols;
            const farH = evalHill(layer.far, nx);
            const farTop = Math.max(2, Math.floor((horizonY - farH) * rows));
            const nearTop = layer.near
              ? Math.max(2, Math.floor((horizonY - evalHill(layer.near, nx)) * rows))
              : horizonRow;
            for (let row = farTop; row < horizonRow; row++) {
              const isNear = row >= nearTop;
              const hCol = isNear ? pal.accentNear : pal.accentFar;
              const ch =
                row === nearTop || row === farTop
                  ? col % 3 === 0
                    ? crest[0]
                    : crest[1]
                  : isNear
                    ? (row + col) % 2 === 0
                      ? fillNear[0]
                      : fillNear[1]
                    : fillFar;
              writeCell(col, row, ch, hCol.r, hCol.g, hCol.b, isNear ? 92 : 95);
            }
          }
          break;
        }

        case "water_surface": {
          const surfRow = Math.max(2, Math.min(rows - 6, Math.round(rows * (layer.surfaceY ?? 0.14))));
          const amp = layer.waveAmp ?? 0.7;
          const freq = layer.waveFreq ?? 0.28;
          const wc = resolveColorSlot(pal, layer.colorSlot ?? "skyTop");
          for (let col = 0; col < cols; col++) {
            const w = Math.round(Math.sin(col * freq + elapsed * 1.9) * amp);
            const r = surfRow + w;
            const ch = (col + Math.floor(elapsed * 3)) % 3 === 0 ? "~" : "-";
            writeCell(col, r, ch, pal.celestial.r, pal.celestial.g, pal.celestial.b, 93);
            if (r + 1 < rows) {
              writeCell(col, r + 1, ".", wc.r, wc.g, wc.b, 96);
            }
          }
          if (layer.causticRays !== false) {
            const rayCount = layer.rayCount ?? 5;
            const rayCol = pal.celestialGlow;
            for (let k = 0; k < rayCount; k++) {
              const baseX = ((k + 0.5) / rayCount + Math.sin(elapsed * 0.4 + k) * 0.03) * cols;
              const depthRows = Math.floor(rows * 0.48);
              for (let dr = 1; dr < depthRows; dr++) {
                const c = Math.round(baseX + dr * 0.32);
                const r = surfRow + dr;
                if (dr % 2 === 0) writeCell(c, r, dr % 4 === 0 ? "/" : ":", rayCol.r, rayCol.g, rayCol.b, 97.5);
              }
            }
          }
          break;
        }

        case "tank_frame": {
          const hoodBot = Math.max(
            2,
            Math.min(Math.floor(rows * 0.22), Math.round(rows * (layer.hoodHeightY ?? 0.14))),
          );
          const leftCol = Math.max(3, Math.round(cols * 0.07));
          const rightCol = Math.min(cols - 4, Math.round(cols * 0.93));
          const sandTop = Math.min(
            rows - 3,
            Math.max(hoodBot + 8, Math.round(rows * (layer.wallBottomY ?? 0.78))),
          );
          const vpCol = cols * 0.5;
          const vpRow = Math.round((hoodBot + sandTop) * 0.48);

          const frameCol = pal.monoMid;
          const dimFrame = pal.monoMuted;
          const lightBar = pal.celestial;
          const beamCol = pal.celestialGlow;
          const waterLine = lerpRgb(pal.celestial, pal.skyTop, 0.45);
          const sandCol = pal.ground;
          const rockFar = pal.accentFar;
          const rockNear = lerpRgb(pal.accentFar, pal.ground, 0.35);
          const rockHi = lerpRgb(rockNear, pal.celestial, 0.28);
          const rockSh = lerpRgb(pal.shadow, rockNear, 0.45);
          const canopyFill = lerpRgb(pal.shadow, frameCol, 0.52);
          const outerWall = lerpRgb(pal.shadow, dimFrame, 0.38);
          const lightShiftX = clamp(-pal.lightDir[0] * 0.35, -0.35, 0.35);

          // 1. Exterior subtle margin vignette + perspective light hood canopy & LED reflector
          const lampL = leftCol + Math.max(3, Math.floor((rightCol - leftCol) * 0.18));
          const lampR = rightCol - Math.max(3, Math.floor((rightCol - leftCol) * 0.18));
          for (let r = 0; r < hoodBot - 1; r++) {
            const tHood = (hoodBot - 1 - r) / Math.max(1, vpRow - hoodBot);
            const hL = Math.round(leftCol + (leftCol - vpCol) * tHood);
            const hR = Math.round(rightCol + (rightCol - vpCol) * tHood);
            writeCell(hL, r, "\\", frameCol.r, frameCol.g, frameCol.b, 93.5);
            writeCell(hR, r, "/", frameCol.r, frameCol.g, frameCol.b, 93.5);
            for (let col = 0; col < cols; col++) {
              if (col <= hL || col >= hR) {
                if ((col + r * 3) % 7 === 0) {
                  writeCell(col, r, ".", outerWall.r, outerWall.g, outerWall.b, 99.4);
                }
                continue;
              }
              if (r === hoodBot - 2 && col >= lampL && col <= lampR) {
                const edgeLed = col === lampL || col === lampR;
                writeCell(
                  col,
                  r,
                  edgeLed ? ":" : col % 5 === 0 ? "#" : "=",
                  lightBar.r,
                  lightBar.g,
                  lightBar.b,
                  92.2,
                );
              } else {
                const ribL = Math.round(lampL - (hoodBot - 1 - r) * 1.5);
                const ribR = Math.round(lampR + (hoodBot - 1 - r) * 1.5);
                if (r < hoodBot - 2 && (col === ribL || col === ribR)) {
                  writeCell(col, r, col === ribL ? "\\" : "/", dimFrame.r, dimFrame.g, dimFrame.b, 94.0);
                } else {
                  const ch = sampleSkyWashGlyph(0.2 - (r / Math.max(1, hoodBot)) * 0.08, col, r);
                  if (ch !== " ") {
                    const hCh = ch === "." || ch === "'" ? "-" : ch;
                    writeCell(col, r, hCh, canopyFill.r, canopyFill.g, canopyFill.b, 95.2);
                  }
                }
              }
            }
          }

          // 2. Back glass frame seams, perspective glass edges
          for (let col = leftCol; col <= rightCol; col++) {
            const topCh = col === leftCol || col === rightCol ? "+" : col >= lampL && col <= lampR ? "=" : "-";
            const topCol = col >= lampL && col <= lampR && col !== leftCol && col !== rightCol ? lightBar : frameCol;
            writeCell(col, hoodBot - 1, topCh, topCol.r, topCol.g, topCol.b, 93.0);
            const botCh = col === leftCol || col === rightCol ? "+" : "-";
            writeCell(col, sandTop, botCh, frameCol.r, frameCol.g, frameCol.b, 95.0);
          }
          for (let row = hoodBot; row < sandTop; row++) {
            writeCell(leftCol, row, "|", frameCol.r, frameCol.g, frameCol.b, 93.5);
            writeCell(rightCol, row, "|", frameCol.r, frameCol.g, frameCol.b, 93.5);
          }
          for (let row = sandTop + 1; row < rows; row++) {
            const tBot = (row - sandTop) / Math.max(1, sandTop - vpRow);
            const cL = Math.round(leftCol + (leftCol - vpCol) * tBot);
            const cR = Math.round(rightCol + (rightCol - vpCol) * tBot);
            writeCell(cL, row, "/", frameCol.r, frameCol.g, frameCol.b, 94.0);
            writeCell(cR, row, "\\", frameCol.r, frameCol.g, frameCol.b, 94.0);
          }

          // 3. Depth-graded underwater atmospheric wash + side glass panels + feathered volumetric caustic god-rays
          const waterSpanRows = Math.max(1, sandTop - hoodBot);
          const rayCount = layer.causticRays !== false ? Math.max(1, layer.rayCount ?? 5) : 0;
          const lampSpanW = Math.max(6, lampR - lampL);
          for (let row = hoodBot; row < sandTop; row++) {
            const ny = (row - hoodBot) / waterSpanRows;
            const upper = lerpRgb(pal.skyTop, pal.skyMid, clamp(ny * 1.35, 0, 1));
            const waterRgb = lerpRgb(upper, pal.skyHorizon, clamp((ny - 0.3) * 1.35, 0, 1));
            const sideWater = lerpRgb(pal.shadow, waterRgb, 0.52);
            const sideDensity = clamp(0.18 * Math.pow(1 - ny, 0.9) + 0.05, 0.04, 0.22);
            const dr = row - hoodBot;
            for (let col = 0; col < cols; col++) {
              if (col === leftCol || col === rightCol) continue;
              if (col < leftCol || col > rightCol) {
                const sCh = sampleSkyWashGlyph(sideDensity, col, row);
                if (sCh !== " ") {
                  writeCell(col, row, sCh, sideWater.r, sideWater.g, sideWater.b, 99.2);
                }
                continue;
              }
              let beamStrength = 0;
              for (let k = 0; k < rayCount; k++) {
                const center =
                  lampL +
                  ((k + 0.5) / rayCount) * lampSpanW +
                  dr * (0.22 + lightShiftX * 0.4) +
                  Math.sin(elapsed * 0.48 + k * 1.35) * 1.4;
                const halfW = 1.45 + dr * 0.15;
                const dist = Math.abs(col - center) / halfW;
                if (dist < 1) {
                  beamStrength += (1 - dist) * (1 - dist) * (1 - ny * 0.52);
                }
              }
              if (beamStrength > 0.16 && dr >= 1) {
                const bRatio = clamp(beamStrength * 0.72, 0.2, 0.9);
                const rc = lerpRgb(waterRgb, beamCol, bRatio);
                const ch =
                  beamStrength > 0.72
                    ? (dr + col) % 3 === 0
                      ? "/"
                      : ":"
                    : sampleSkyWashGlyph(clamp(0.18 + beamStrength * 0.42, 0.12, 0.58), col, row);
                if (ch !== " ") {
                  writeCell(col, row, ch, rc.r, rc.g, rc.b, 97.2);
                  continue;
                }
              }
              const shimmer = Math.sin(col * 0.18 + row * 0.45 - elapsed * 1.2) * 0.035;
              const washDensity = clamp(0.24 * Math.pow(1 - ny, 0.92) + 0.06 + shimmer, 0.05, 0.3);
              const ch = sampleSkyWashGlyph(washDensity, col, row);
              if (ch !== " ") {
                writeCell(col, row, ch, waterRgb.r, waterRgb.g, waterRgb.b, 99.0);
              }
            }
          }

          // 4. Multi-row animated water surface meniscus + specular highlights across glass width
          for (let col = 1; col < cols - 1; col++) {
            const wOff = Math.round(Math.sin(col * 0.24 + elapsed * 1.85) * 0.55);
            const sr = Math.max(hoodBot, Math.min(sandTop - 3, hoodBot + wOff));
            const sparkle = (col + Math.floor(elapsed * 3.1)) % 4 === 0;
            const crestCh = sparkle ? "~" : col % 2 === 0 ? "-" : "=";
            writeCell(col, sr, crestCh, waterLine.r, waterLine.g, waterLine.b, 92.5);
            if (sr + 1 < sandTop) {
              const subCol = lerpRgb(pal.skyTop, lightBar, 0.3);
              const subCh = (col + Math.floor(elapsed * 2.2)) % 3 === 0 ? "~" : "'";
              writeCell(col, sr + 1, subCh, subCol.r, subCol.g, subCol.b, 95.0);
            }
            if (sr + 2 < sandTop && col > leftCol && col < rightCol && (col + Math.floor(elapsed * 1.5)) % 3 === 0) {
              writeCell(col, sr + 2, ".", pal.skyTop.r, pal.skyTop.g, pal.skyTop.b, 96.2);
            }
          }

          // 5. Dual-depth sculpted aquascape ridges & rocks (far silhouette + near top-lit mounds)
          if (layer.rockSilhouette !== false) {
            const glassW = Math.max(1, rightCol - leftCol);
            for (let col = leftCol + 1; col < rightCol; col++) {
              const nx = (col - leftCol) / glassW;
              const farH =
                Math.sin(nx * 4.8 + 0.5) * 1.6 + Math.cos(nx * 10.6 - 0.9) * 0.8 + 2.5;
              const farTop = Math.max(hoodBot + 3, sandTop - Math.max(1, Math.round(farH)));
              const nearLeft = Math.exp(-Math.pow((nx - 0.2) / 0.16, 2)) * 4.4;
              const nearRight = Math.exp(-Math.pow((nx - 0.8) / 0.18, 2)) * 4.9;
              const slopeSign = nx < 0.5 ? nx - 0.2 : nx - 0.8;
              const nearH = nearLeft + nearRight + Math.sin(nx * 14.0) * 0.5;
              const nearTop = nearH > 1.2 ? Math.max(hoodBot + 3, sandTop - Math.round(nearH)) : sandTop;

              for (let row = farTop; row < sandTop; row++) {
                if (row >= nearTop) {
                  const isCrest = row === nearTop;
                  const lit = slopeSign * pal.lightDir[0] < 0 || row <= nearTop + 1;
                  const rc = lit ? rockHi : rockSh;
                  const ch = isCrest
                    ? col % 3 === 0
                      ? "^"
                      : "_"
                    : lit
                      ? (row + col) % 2 === 0
                        ? ";"
                        : ":"
                      : (row + col) % 2 === 0
                        ? ","
                        : ".";
                  writeCell(col, row, ch, rc.r, rc.g, rc.b, 95.6);
                } else {
                  const ch = row === farTop ? (col % 3 === 0 ? "^" : "~") : (row + col) % 2 === 0 ? "." : ":";
                  writeCell(col, row, ch, rockFar.r, rockFar.g, rockFar.b, 96.5);
                }
              }
            }
          }

          // 6. Organic 1-point perspective rippled sand bed + shimmering caustic light web
          const bedRows = Math.max(1, rows - sandTop);
          for (let row = sandTop + 1; row < rows; row++) {
            const dy = row - sandTop;
            const fy = dy / bedRows;
            const perspExpand = 1 + dy / Math.max(2, sandTop - vpRow);
            const edgeL = Math.round(leftCol + (leftCol - vpCol) * (dy / Math.max(1, sandTop - vpRow)));
            const edgeR = Math.round(rightCol + (rightCol - vpCol) * (dy / Math.max(1, sandTop - vpRow)));
            const bedCol = lerpRgb(lerpRgb(pal.shadow, sandCol, 0.42), sandCol, clamp(fy * 1.15, 0, 1));
            for (let col = Math.max(0, edgeL + 1); col < Math.min(cols, edgeR); col++) {
              const u = (col - vpCol) / Math.max(6, ((rightCol - leftCol) * 0.5 * perspExpand) / 3.0);
              const caustic =
                Math.sin(col * 0.26 + row * 0.62 - elapsed * 1.5) +
                Math.cos(col * 0.17 - row * 0.46 + elapsed * 1.15);
              if (layer.causticBed !== false && caustic > 1.05) {
                const ct = clamp((caustic - 1.05) * 0.9, 0, 1);
                const cc = lerpRgb(beamCol, pal.celestial, ct);
                const ch = caustic > 1.52 ? ":" : caustic > 1.28 ? "'" : ".";
                writeCell(col, row, ch, cc.r, cc.g, cc.b, 95.8);
              } else {
                const ripple = Math.sin(u * 3.6 + dy * 0.95);
                const h = hashCell(col + 13, row * 3);
                if (ripple > 0.72) {
                  writeCell(col, row, (col + dy) % 3 === 0 ? "~" : "-", bedCol.r, bedCol.g, bedCol.b, 96.8);
                } else if (h > 0.88 && dy >= 2) {
                  writeCell(col, row, h > 0.96 ? "o" : ",", bedCol.r, bedCol.g, bedCol.b, 97.2);
                } else if ((col + row * 2) % 3 === 0) {
                  writeCell(col, row, ".", bedCol.r, bedCol.g, bedCol.b, 98.0);
                }
              }
            }
          }

          // 7. Delicate glass corner sheen highlights
          if (layer.glassSheen !== false) {
            for (let k = 0; k < 4; k++) {
              writeCell(leftCol + 3 + k, hoodBot + 3 + k, "/", pal.celestial.r, pal.celestial.g, pal.celestial.b, 97.0);
              writeCell(rightCol - 3 - k, hoodBot + 4 + k, "/", pal.celestial.r, pal.celestial.g, pal.celestial.b, 97.0);
            }
          }
          break;
        }

        case "shoreline": {
          const wz = this.space.waterZone;
          const horizonRow = Math.max(2, Math.round(horizonY * rows));
          const foam = layer.foamGlyphs ?? ["~", "-"];
          const slopeRows = layer.bankSlopeRows ?? 2;
          const wetSandCol = lerpRgb(pal.ground, pal.accentFar, 0.34);
          const foamCol = lerpRgb(pal.celestial, pal.monoInk, pal.isDark ? 0.22 : 0.06);
          const waterShallow = lerpRgb(pal.skyTop, pal.accentNear, 0.28);
          const waterDeep = lerpRgb(pal.skyTop, pal.accentFar, 0.56);

          for (let col = 0; col < cols; col++) {
            const nx = col / Math.max(1, cols - 1);
            const shoreZ = this.space.shoreZAt ? this.space.shoreZAt(nx, elapsed) : (wz?.shoreZ ?? 0.44);
            const shoreRow = Math.max(horizonRow + 3, Math.min(rows - 5, Math.round(this.space.zToScreenY(shoreZ, rows))));

            // Back sandy beach down to shoreline
            for (let row = horizonRow; row < shoreRow; row++) {
              const isWet = row >= shoreRow - slopeRows;
              const sc = isWet ? wetSandCol : pal.ground;
              const h = hashCell(col, row);
              if (isWet) {
                if ((col + row) % 3 === 0 || h > 0.72) {
                  writeCell(col, row, h > 0.85 ? ":" : ",", sc.r, sc.g, sc.b, 94.2);
                }
              } else if (row === horizonRow) {
                if (col % 4 === 0) writeCell(col, row, "-", sc.r, sc.g, sc.b, 95.6);
              } else if (h > 0.91) {
                writeCell(col, row, h > 0.965 ? "*" : "'", sc.r, sc.g, sc.b, 95.8);
              } else if (h < 0.06) {
                writeCell(col, row, ".", sc.r, sc.g, sc.b, 96.4);
              }
            }

            // Dynamic foaming surf line
            const crestCh = (col + Math.floor(elapsed * 3.0)) % 3 === 0 ? foam[0] : foam[1];
            writeCell(col, shoreRow, crestCh, foamCol.r, foamCol.g, foamCol.b, 91.5);
            if (shoreRow + 1 < rows && (col + Math.floor(elapsed * 2)) % 2 === 0) {
              writeCell(col, shoreRow + 1, ".", waterShallow.r, waterShallow.g, waterShallow.b, 93.2);
            }

            // Foreground underwater cutaway (cooler water tint, light rays, ripples & sandy floor)
            const waterSpan = Math.max(2, rows - 1 - shoreRow);
            for (let row = shoreRow + 1; row < rows; row++) {
              const wt = (row - shoreRow) / waterSpan;
              const wc = lerpRgb(waterShallow, waterDeep, wt);
              const caustic = Math.sin(col * 0.28 + row * 0.65 - elapsed * 1.5) + Math.cos(col * 0.19 - row * 0.45 + elapsed * 1.1);
              if (row >= rows - 2) {
                if (layer.causticBed !== false && caustic > 1.2) {
                  writeCell(col, row, ":", pal.celestialGlow.r, pal.celestialGlow.g, pal.celestialGlow.b, 94.5);
                } else if (hashCell(col + 11, row) > 0.72) {
                  writeCell(col, row, hashCell(col, row) > 0.93 ? "o" : ".", pal.ground.r, pal.ground.g, pal.ground.b, 95.2);
                } else {
                  writeCell(col, row, "~", pal.ground.r, pal.ground.g, pal.ground.b, 96.2);
                }
              } else if (layer.ripples !== false && (row - shoreRow) % 3 === 1 && (col + row + Math.floor(elapsed * 2.2)) % 5 === 0) {
                writeCell(col, row, "~", wc.r, wc.g, wc.b, 96.0);
              } else if (!pal.isDark || theme === "sunset") {
                if ((col - Math.round(row * 0.35) + 120) % 14 === 0 && row % 2 === 0) {
                  writeCell(col, row, "/", pal.celestialGlow.r, pal.celestialGlow.g, pal.celestialGlow.b, 97.4);
                } else if ((col + row * 3) % 7 === 0) {
                  writeCell(col, row, ".", wc.r, wc.g, wc.b, 97.8);
                }
              } else if ((col + row * 3) % 7 === 0) {
                writeCell(col, row, ".", wc.r, wc.g, wc.b, 97.8);
              }
            }
          }
          break;
        }

        case "seaweed": {
          const botRow = Math.min(rows - 1, Math.round(rows * this.space.floorBottomY));
          const colRgb = resolveColorSlot(pal, layer.colorSlot ?? "accentNear");
          for (let i = 0; i < layer.strands.length; i++) {
            const st = layer.strands[i];
            const baseCol = Math.round(st.x * cols);
            const hRows = Math.max(2, Math.round(st.height * rows));
            const glyphs = st.glyphs ?? ["(", ")"];
            const strandDepth = st.foreground
              ? (st.depth ?? 3.4)
              : st.z !== undefined
                ? depthForZ(st.z) + 2.8
                : (st.depth ?? 91);
            const strandCol = st.foreground
              ? lerpRgb(colRgb, pal.celestial, 0.14)
              : st.z !== undefined && st.z < 0.4
                ? lerpRgb(colRgb, pal.skyMid, 0.34)
                : colRgb;
            for (let dr = 0; dr < hRows; dr++) {
              const row = botRow - dr;
              if (row < 1) break;
              const sway = Math.sin(
                dr * 0.52 - elapsed * (st.swayFreq ?? 1.8) + (st.phase ?? i * 1.1),
              );
              const off = Math.round(sway * (st.swayAmp ?? 1.2) * (dr / hRows));
              const isLeaf = dr > 1 && dr < hRows - 1 && (dr + i) % 3 === 0 && glyphs[0] === "(";
              const ch = isLeaf
                ? sway >= 0
                  ? "}"
                  : "{"
                : sway >= 0
                  ? glyphs[1]
                  : glyphs[0];
              writeCell(baseCol + off, row, ch, strandCol.r, strandCol.g, strandCol.b, strandDepth);
            }
          }
          break;
        }

        case "room_frame": {
          const wallBot = Math.max(5, Math.min(rows - 5, Math.round(rows * (layer.wallBottomY ?? horizonY))));
          const frameCol = pal.monoMuted;
          const trimCol = pal.monoMid;
          const floorRgb = pal.ground;
          const pat = layer.floorPattern ?? "tatami";

          if (pat !== "tatami") {
            for (let col = 0; col < cols; col++) {
              writeCell(col, wallBot, "=", trimCol.r, trimCol.g, trimCol.b, 95);
            }
            for (let row = wallBot + 1; row < Math.floor(rows * 0.94); row++) {
              for (let col = 0; col < cols; col++) {
                if (pat === "wood") {
                  if ((row - wallBot) % 3 === 0) {
                    writeCell(col, row, "-", floorRgb.r, floorRgb.g, floorRgb.b, 96);
                  } else if ((col + row * 9) % 18 === 0) {
                    writeCell(col, row, "|", floorRgb.r, floorRgb.g, floorRgb.b, 96);
                  }
                } else if (pat === "tile") {
                  if ((row - wallBot) % 3 === 0) {
                    writeCell(col, row, col % 6 === 0 ? "+" : "-", floorRgb.r, floorRgb.g, floorRgb.b, 96);
                  } else if (col % 6 === 0) {
                    writeCell(col, row, "|", floorRgb.r, floorRgb.g, floorRgb.b, 96);
                  }
                }
              }
            }
            if (layer.window) {
              const w = layer.window;
              const c0 = Math.max(2, Math.floor(w.x0 * cols));
              const c1 = Math.min(cols - 3, Math.ceil(w.x1 * cols));
              const r0 = Math.max(1, Math.floor(w.y0 * rows));
              const r1 = Math.min(wallBot - 1, Math.ceil(w.y1 * rows));
              const midC = Math.floor((c0 + c1) / 2);
              const midR = Math.floor((r0 + r1) / 2);
              if (w.showSky !== false) {
                for (let row = r0 + 1; row < r1; row++) {
                  const ny = (row - r0) / Math.max(1, r1 - r0);
                  const skyRgb = sampleSkyRowColor(pal, ny);
                  for (let col = c0 + 1; col < c1; col++) {
                    const nx = (col - c0) / Math.max(1, c1 - c0);
                    if (theme === "night" && hashCell(col * 3, row * 5) > 0.94) {
                      writeCell(col, row, "*", pal.celestial.r, pal.celestial.g, pal.celestial.b, 97);
                    } else if (
                      theme !== "night" &&
                      Math.hypot((nx - 0.72) * 1.4, ny - 0.28) < 0.16
                    ) {
                      writeCell(col, row, "o", pal.celestial.r, pal.celestial.g, pal.celestial.b, 97);
                    } else {
                      const ch = sampleSkyWashGlyph(0.26 + ny * 0.22, col, row);
                      if (ch !== " ") writeCell(col, row, ch, skyRgb.r, skyRgb.g, skyRgb.b, 98.5);
                    }
                  }
                }
              }
              for (let col = c0; col <= c1; col++) {
                writeCell(col, r0, col === c0 || col === c1 ? "+" : "-", trimCol.r, trimCol.g, trimCol.b, 93);
                writeCell(col, r1, col === c0 || col === c1 ? "+" : "-", trimCol.r, trimCol.g, trimCol.b, 93);
                if (w.mullions !== false && r1 - r0 >= 5) {
                  writeCell(col, midR, col === c0 || col === c1 ? "+" : "-", frameCol.r, frameCol.g, frameCol.b, 94);
                }
              }
              for (let row = r0 + 1; row < r1; row++) {
                writeCell(c0, row, "|", trimCol.r, trimCol.g, trimCol.b, 93);
                writeCell(c1, row, "|", trimCol.r, trimCol.g, trimCol.b, 93);
                if (w.mullions !== false && c1 - c0 >= 8) {
                  writeCell(midC, row, row === midR ? "+" : "|", frameCol.r, frameCol.g, frameCol.b, 94);
                }
              }
            }
            break;
          }

          // Rich 1-point perspective Japanese washitsu (tatami room)
          const ceilRow = Math.max(1, Math.min(wallBot - 5, Math.round(rows * 0.09)));
          const leftCol = Math.max(4, Math.round(cols * 0.08));
          const rightCol = Math.min(cols - 5, Math.round(cols * 0.92));
          const vpCol = cols * 0.5;
          const vpRow = Math.max(ceilRow + 1, Math.round((ceilRow + wallBot) * 0.52));
          const warmTheme = theme === "sunset" || theme === "night";
          const sunBeamCol = lerpRgb(floorRgb, pal.mote, theme === "night" ? 0.42 : 0.58);
          const shojiPaper = lerpRgb(pal.monoMid, pal.mote, warmTheme ? 0.48 : 0.24);
          const wallBase = lerpRgb(pal.shadow, frameCol, pal.isDark ? 0.55 : 0.72);
          const wallLit = lerpRgb(wallBase, pal.mote, warmTheme ? 0.34 : 0.26);
          const ceilWood = lerpRgb(pal.shadow, frameCol, 0.65);
          const tatamiDark = lerpRgb(pal.shadow, floorRgb, pal.isDark ? 0.68 : 0.84);
          const tatamiLight = lerpRgb(floorRgb, pal.mote, 0.16);
          const tokoWash = lerpRgb(pal.shadow, wallBase, 0.62);

          // 1. Ceiling (warm perspective wood plank wash, saobuchi ribs & top nageshi lintel)
          for (let r = 0; r < ceilRow; r++) {
            const tCeil = (ceilRow - r) / Math.max(1, vpRow - ceilRow);
            const cEdgeL = Math.round(leftCol + (leftCol - vpCol) * tCeil);
            const cEdgeR = Math.round(rightCol + (rightCol - vpCol) * tCeil);
            writeCell(cEdgeL, r, "\\", trimCol.r, trimCol.g, trimCol.b, 94);
            writeCell(cEdgeR, r, "/", trimCol.r, trimCol.g, trimCol.b, 94);
            const cDens = 0.28 - (r / Math.max(1, ceilRow)) * 0.1;
            for (let col = Math.max(0, cEdgeL + 1); col < Math.min(cols, cEdgeR); col++) {
              const ch = sampleSkyWashGlyph(cDens, col, r);
              if (ch !== " ") writeCell(col, r, ch, ceilWood.r, ceilWood.g, ceilWood.b, 98.5);
            }
            for (const ribFrac of [0.28, 0.5, 0.72]) {
              const bx = leftCol + (rightCol - leftCol) * ribFrac;
              const rx = Math.round(bx + (bx - vpCol) * tCeil);
              const sym = ribFrac < 0.45 ? "\\" : ribFrac > 0.55 ? "/" : "|";
              writeCell(rx, r, sym, trimCol.r, trimCol.g, trimCol.b, 95.5);
            }
          }
          for (let col = Math.max(0, leftCol); col <= Math.min(cols - 1, rightCol); col++) {
            const ch = col === leftCol || col === rightCol ? "+" : "=";
            writeCell(col, ceilRow, ch, trimCol.r, trimCol.g, trimCol.b, 93.8);
          }

          // 2. Corner hashira posts & ambient-lit earthen plaster wall (jurakukabe) + side dado walls
          let winC0 = Math.max(leftCol + 3, Math.floor((layer.window?.x0 ?? 0.34) * cols));
          let winC1 = Math.min(rightCol - 2, Math.ceil((layer.window?.x1 ?? 0.86) * cols));
          if (winC1 - winC0 < 16) {
            winC0 = Math.max(leftCol + 2, Math.floor(cols * 0.25));
            winC1 = Math.min(rightCol - 2, Math.ceil(cols * 0.85));
          }
          const winMidC = (winC0 + winC1) * 0.5;
          const wainRow = ceilRow + Math.round((wallBot - ceilRow) * 0.42);
          for (let row = ceilRow + 1; row < wallBot; row++) {
            writeCell(leftCol, row, "|", trimCol.r, trimCol.g, trimCol.b, 93.5);
            writeCell(rightCol, row, "|", trimCol.r, trimCol.g, trimCol.b, 93.5);
            const yFrac = (row - ceilRow) / Math.max(1, wallBot - ceilRow);
            for (let col = leftCol + 1; col < rightCol; col++) {
              const distWin = Math.abs(col - winMidC) / Math.max(1, cols * 0.5);
              let warmth = clamp(1 - distWin * 1.15, 0, 1) * (0.45 + 0.3 * yFrac);
              if (warmTheme) {
                const dLantern = Math.hypot((col / cols - 0.865) * 2.2, (row / rows - 0.44) * 3.0);
                warmth = Math.max(warmth, clamp(1 - dLantern * 2.1, 0, 1));
              }
              const wc = lerpRgb(wallBase, wallLit, warmth);
              const wDens = 0.14 + warmth * 0.18 + yFrac * 0.06;
              const ch = sampleSkyWashGlyph(wDens, col, row);
              if (ch !== " ") writeCell(col, row, ch, wc.r, wc.g, wc.b, 98.8);
            }
            for (let col = 0; col < cols; col++) {
              if (col >= leftCol && col <= rightCol) continue;
              if (row === wainRow) {
                writeCell(col, row, "-", trimCol.r, trimCol.g, trimCol.b, 95.0);
              } else if (row > wainRow) {
                if ((col + row * 2) % 4 === 0) {
                  writeCell(col, row, col < leftCol ? "\\" : "/", ceilWood.r, ceilWood.g, ceilWood.b, 98.2);
                }
              } else {
                const sch = sampleSkyWashGlyph(0.18, col, row);
                if (sch !== " ") writeCell(col, row, sch, wallBase.r, wallBase.g, wallBase.b, 98.6);
              }
            }
          }

          // Floor edge perspective boundaries & baseboard (shikii)
          for (let col = leftCol; col <= rightCol; col++) {
            const ch = col === leftCol || col === rightCol ? "+" : "=";
            writeCell(col, wallBot, ch, trimCol.r, trimCol.g, trimCol.b, 94.0);
          }

          // 3. Shoji yukimi window with glowing kumiko screens & mini-outdoor animated garden view
          let openL = winC0 + 4;
          let openR = winC1 - 4;
          if (layer.window && winC1 > winC0 + 8) {
            const w = layer.window;
            const r0 = Math.max(ceilRow + 1, Math.floor(w.y0 * rows));
            const r1 = Math.min(wallBot - 1, Math.ceil(w.y1 * rows));
            const shojiW = Math.max(3, Math.min(9, Math.floor((winC1 - winC0) * 0.2)));
            openL = winC0 + shojiW;
            openR = winC1 - shojiW;
            const shojiSplitR = r0 + Math.max(2, Math.floor((r1 - r0) * 0.65));
            const carveWinClouds = (theme === "day" || theme === "morning") && weather.kind === "clear";
            const cloudRampW: RGB[] = [
              pal.cloudShade,
              lerpRgb(pal.cloudShade, pal.cloudLight, 0.35),
              lerpRgb(pal.cloudShade, pal.cloudLight, 0.7),
              pal.cloudLight,
            ];

            if (w.showSky !== false) {
              for (let row = r0 + 1; row < r1; row++) {
                const ny = (row - r0) / Math.max(1, r1 - r0);
                const skyRgb = sampleSkyRowColor(pal, ny);
                const cThr = theme === "day" ? 0.48 : theme === "sunset" ? 0.54 : 0.64;
                for (let col = winC0 + 1; col < winC1; col++) {
                  const inLeftShoji = col < openL && row < shojiSplitR;
                  const inRightShoji = col > openR && row < shojiSplitR;
                  if (inLeftShoji || inRightShoji) {
                    const localC = inLeftShoji ? col - winC0 : winC1 - col;
                    const localR = row - r0;
                    const isGridR = localR % 2 === 0;
                    const isGridC = localC % 3 === 0;
                    if (isGridR && isGridC) {
                      writeCell(col, row, "+", frameCol.r, frameCol.g, frameCol.b, 94.5);
                    } else if (isGridR) {
                      writeCell(col, row, "-", frameCol.r, frameCol.g, frameCol.b, 94.8);
                    } else if (isGridC) {
                      writeCell(col, row, "|", frameCol.r, frameCol.g, frameCol.b, 94.8);
                    } else {
                      const paperGlow = lerpRgb(shojiPaper, pal.celestialGlow, ny * 0.22 + (warmTheme ? 0.14 : 0.04));
                      writeCell(col, row, (col + row) % 2 === 0 ? ":" : ".", paperGlow.r, paperGlow.g, paperGlow.b, 96.2);
                    }
                    continue;
                  }

                  const nx = (col - openL) / Math.max(1, openR - openL);
                  const farRidge = r1 - 2 - Math.round(1.4 + Math.sin(nx * 4.4 + 0.4) * 1.1);
                  const nearRidge = r1 - 1 - Math.round(0.8 + Math.cos(nx * 7.2 - 0.5) * 0.7);
                  const bambooSway = Math.round(Math.sin(elapsed * 1.1 + row * 0.55) * 0.45);
                  const bCols = [openL + 3 + bambooSway, openR - 2 + bambooSway, openR - 5 + bambooSway];
                  const isBamboo = openR - openL >= 10 && row >= r1 - 4 && bCols.includes(col);
                  if (row === r1 - 1 && (col - openL) % 4 === 0) {
                    writeCell(col, row, "=", trimCol.r, trimCol.g, trimCol.b, 94.6);
                  } else if (isBamboo) {
                    const leaf = row === r1 - 4 || ((row + col) % 3 === 0 && col === openR - 5 + bambooSway);
                    writeCell(col, row, leaf ? "/" : "|", pal.accentNear.r, pal.accentNear.g, pal.accentNear.b, 95.2);
                  } else if (row >= nearRidge) {
                    const ch = row === nearRidge ? "^" : ":";
                    writeCell(col, row, ch, pal.accentNear.r, pal.accentNear.g, pal.accentNear.b, 95.8);
                  } else if (row >= farRidge) {
                    const ch = row === farRidge ? "~" : ".";
                    writeCell(col, row, ch, pal.accentFar.r, pal.accentFar.g, pal.accentFar.b, 96.4);
                  } else {
                    const rawC = cloudDensity(nx * 0.65, ny * 1.1, elapsed, 1.5);
                    if (rawC > cThr) {
                      const str = clamp((rawC - cThr) / (1 - cThr), 0, 1);
                      const cCh = sampleSculptGlyph(str * (carveWinClouds ? 0.44 : 0.62), col, row);
                      if (cCh !== " ") {
                        const cc = cloudRampW[clamp(Math.round(str * 3), 0, 3)];
                        writeCell(col, row, cCh, cc.r, cc.g, cc.b, 97.0);
                        continue;
                      }
                    }
                    const dCel = Math.hypot((nx - 0.72) * 1.4, ny - 0.27);
                    if (theme !== "night" && dCel < 0.24) {
                      const core = dCel < 0.13;
                      writeCell(
                        col,
                        row,
                        core ? (dCel < 0.06 ? "@" : "o") : ":",
                        core ? pal.celestial.r : pal.celestialGlow.r,
                        core ? pal.celestial.g : pal.celestialGlow.g,
                        core ? pal.celestial.b : pal.celestialGlow.b,
                        core ? 96.0 : 97.4,
                      );
                    } else if (theme === "night" && dCel < 0.15) {
                      writeCell(col, row, dCel < 0.09 ? ")" : ".", pal.celestial.r, pal.celestial.g, pal.celestial.b, 96.2);
                    } else if (theme === "night" && hashCell(col * 3, row * 5) > 0.91) {
                      writeCell(col, row, "*", pal.celestial.r, pal.celestial.g, pal.celestial.b, 97.0);
                    } else {
                      const ch = sampleSkyWashGlyph(0.28 + ny * 0.22, col, row);
                      if (ch !== " ") writeCell(col, row, ch, skyRgb.r, skyRgb.g, skyRgb.b, 98.5);
                    }
                  }
                }
              }
            }

            // Outer frame & inner shoji stiles
            for (let col = winC0; col <= winC1; col++) {
              const edgeCh = col === winC0 || col === winC1 ? "+" : "=";
              writeCell(col, r0, edgeCh, trimCol.r, trimCol.g, trimCol.b, 93);
              writeCell(col, r1, edgeCh, trimCol.r, trimCol.g, trimCol.b, 93);
              if (col <= openL || col >= openR) {
                const barCh = col === winC0 || col === openL || col === openR || col === winC1 ? "+" : "-";
                writeCell(col, shojiSplitR, barCh, trimCol.r, trimCol.g, trimCol.b, 93.5);
              }
            }
            for (let row = r0 + 1; row < r1; row++) {
              writeCell(winC0, row, "|", trimCol.r, trimCol.g, trimCol.b, 93);
              writeCell(winC1, row, "|", trimCol.r, trimCol.g, trimCol.b, 93);
              writeCell(openL, row, "|", trimCol.r, trimCol.g, trimCol.b, 93.5);
              writeCell(openR, row, "|", trimCol.r, trimCol.g, trimCol.b, 93.5);
            }
          }

          // 4. Recessed tokonoma alcove (recess wash, oak plinth, ink kakejiku scroll, flower vase)
          const tokoL = leftCol + 2;
          const tokoR = winC0 - 2;
          const tokoW = tokoR - tokoL + 1;
          if (tokoW >= 12 && wallBot - ceilRow >= 7) {
            const tokoTop = ceilRow + 1;
            const tokoBot = wallBot - 1;
            for (let col = tokoL; col <= tokoR; col++) {
              writeCell(col, tokoTop, col === tokoR ? "+" : "-", trimCol.r, trimCol.g, trimCol.b, 93.5);
              writeCell(col, tokoBot, col === tokoR ? "+" : "=", trimCol.r, trimCol.g, trimCol.b, 93.5);
            }
            for (let row = tokoTop + 1; row < tokoBot; row++) {
              writeCell(tokoR, row, "|", trimCol.r, trimCol.g, trimCol.b, 93.5);
              for (let col = tokoL; col < tokoR; col++) {
                const rch = sampleSkyWashGlyph(0.24, col, row);
                if (rch !== " ") writeCell(col, row, rch, tokoWash.r, tokoWash.g, tokoWash.b, 98.0);
              }
            }
            const sMid = Math.floor((tokoL + tokoR - 1) * 0.5);
            const sHalf = Math.min(4, Math.max(2, Math.floor((tokoW - 4) * 0.35)));
            const scL = sMid - sHalf;
            const scR = sMid + sHalf;
            const scTop = tokoTop + 1;
            const scBot = Math.max(scTop + 3, tokoBot - 2);
            for (let col = scL; col <= scR; col++) {
              writeCell(col, scTop, col === scL || col === scR ? "o" : "-", trimCol.r, trimCol.g, trimCol.b, 94.2);
              writeCell(col, scBot, col === scL || col === scR ? "o" : "=", trimCol.r, trimCol.g, trimCol.b, 94.2);
            }
            for (let row = scTop + 1; row < scBot; row++) {
              writeCell(scL, row, "|", frameCol.r, frameCol.g, frameCol.b, 94.5);
              writeCell(scR, row, "|", frameCol.r, frameCol.g, frameCol.b, 94.5);
              if (row === scTop + 1 && sMid - scL >= 2) {
                writeCell(sMid - 1, row, "/", pal.monoInk.r, pal.monoInk.g, pal.monoInk.b, 94.8);
                writeCell(sMid, row, "^", pal.monoInk.r, pal.monoInk.g, pal.monoInk.b, 94.8);
                writeCell(sMid + 1, row, "\\", pal.monoInk.r, pal.monoInk.g, pal.monoInk.b, 94.8);
              } else if (row === scTop + 2 && sMid - scL >= 2) {
                writeCell(sMid, row, "~", frameCol.r, frameCol.g, frameCol.b, 94.8);
                if (scR - sMid >= 2) writeCell(sMid + 1, row, "o", pal.monoAccent.r, pal.monoAccent.g, pal.monoAccent.b, 94.8);
              }
            }
            const vaseC = Math.min(tokoR - 3, scR + 2);
            if (vaseC + 1 < tokoR) {
              writeCell(vaseC, tokoBot - 1, "(", pal.monoAccent.r, pal.monoAccent.g, pal.monoAccent.b, 94.0);
              writeCell(vaseC + 1, tokoBot - 1, ")", pal.monoAccent.r, pal.monoAccent.g, pal.monoAccent.b, 94.0);
              if (tokoBot - 2 > tokoTop) {
                writeCell(vaseC, tokoBot - 2, "*", pal.accentNear.r, pal.accentNear.g, pal.accentNear.b, 94.0);
                writeCell(vaseC + 1, tokoBot - 2, "/", pal.accentNear.r, pal.accentNear.g, pal.accentNear.b, 94.0);
              }
            }
          }

          // 5. Woven 1-pt perspective tatami floor + mullioned sun/moon light pool & andon glow
          const maxFloorRow = Math.floor(rows * 0.96);
          const floorH = Math.max(3, maxFloorRow - wallBot);
          const bandNorms = [0.16, 0.37, 0.64];
          const seamRows = new Set<number>(
            bandNorms.map((f) => wallBot + Math.max(1, Math.round(Math.pow(f, 1.32) * floorH))),
          );
          const backHalfW = Math.max(12, (rightCol - leftCol) * 0.5);
          const lightTiltX = clamp(-pal.lightDir[0] * 0.9, -0.6, 0.6);
          const beamSpanL = openL;
          const beamSpanR = openR;
          const midMullionCol = Math.floor((beamSpanL + beamSpanR) * 0.5);

          for (let row = wallBot + 1; row < maxFloorRow; row++) {
            const dyRow = row - wallBot;
            const perspExpand = 1 + dyRow / Math.max(2, wallBot - vpRow);
            const wallEdgeL = Math.round(leftCol + (leftCol - vpCol) * (dyRow / Math.max(1, wallBot - vpRow)));
            const wallEdgeR = Math.round(rightCol + (rightCol - vpCol) * (dyRow / Math.max(1, wallBot - vpRow)));
            const isHorizSeam = seamRows.has(row);
            const bandIdx = bandNorms.filter((f) => row > wallBot + Math.round(Math.pow(f, 1.32) * floorH)).length;
            const floorFrac = dyRow / floorH;
            const matTone = lerpRgb(tatamiDark, tatamiLight, clamp(floorFrac * 0.85, 0, 1));
            const beamMin = beamSpanL + lightTiltX * floorFrac * cols * 0.16 - floorFrac * 3;
            const beamMax = beamSpanR + lightTiltX * floorFrac * cols * 0.16 + floorFrac * 5;
            const beamShift = lightTiltX * floorFrac * cols * 0.16;
            const inBeamDepth = floorFrac > 0.03 && floorFrac < 0.78;

            for (let col = 0; col < cols; col++) {
              if (col === wallEdgeL && wallEdgeL >= 0) {
                writeCell(col, row, "/", trimCol.r, trimCol.g, trimCol.b, 94.5);
                continue;
              }
              if (col === wallEdgeR && wallEdgeR < cols) {
                writeCell(col, row, "\\", trimCol.r, trimCol.g, trimCol.b, 94.5);
                continue;
              }
              if (col < wallEdgeL || col > wallEdgeR) {
                const swCh = sampleSkyWashGlyph(0.16, col, row);
                if (swCh !== " ") writeCell(col, row, swCh, wallBase.r, wallBase.g, wallBase.b, 98.5);
                continue;
              }

              const halfMatUnit = (backHalfW * perspExpand) / 2.2;
              const u = (col - vpCol) / Math.max(6, halfMatUnit);
              const stagger = bandIdx % 2 === 0 ? 0 : 0.5;
              const uShift = u + stagger;
              const seamDist = Math.abs(uShift - Math.round(uShift));
              const isVertSeam = seamDist * halfMatUnit < 0.52;

              if (isHorizSeam) {
                writeCell(col, row, isVertSeam ? "+" : "-", frameCol.r, frameCol.g, frameCol.b, 95.6);
                continue;
              }
              if (isVertSeam) {
                const diagCh = col < vpCol - 2 ? "/" : col > vpCol + 2 ? "\\" : "|";
                writeCell(col, row, diagCh, frameCol.r, frameCol.g, frameCol.b, 95.6);
                continue;
              }

              const beamCenter = (beamMin + beamMax) * 0.5;
              const beamHalf = Math.max(1, (beamMax - beamMin) * 0.5);
              const mullionGap = Math.abs(col - (midMullionCol + beamShift)) < 0.9;
              const beamEdgeFade =
                inBeamDepth && theme !== "light" && !mullionGap
                  ? clamp(1 - Math.abs(col - beamCenter) / beamHalf, 0, 1)
                  : 0;
              const lanternGlow = warmTheme
                ? clamp(1 - Math.hypot((col / cols - 0.865) * 3.0, (row / rows - 0.52) * 3.6) * 2.1, 0, 1)
                : 0;
              const lightBoost = Math.max(beamEdgeFade, lanternGlow * 0.8);

              if (lightBoost > 0.14) {
                const lc = lerpRgb(sunBeamCol, pal.celestial, lightBoost * 0.35);
                const lCh = sampleSkyWashGlyph(0.14 + lightBoost * 0.2, col, row);
                if (lCh !== " ") {
                  writeCell(col, row, lCh, lc.r, lc.g, lc.b, 96.6);
                  continue;
                }
              }

              const matTile = Math.floor(uShift) + bandIdx;
              const weaveHit =
                matTile % 2 === 0
                  ? (col % 2 === 0 && (row + col) % 3 !== 0)
                  : (row % 2 === 0 && col % 3 !== 0);
              if (weaveHit && hashCell(col + 5, row * 2) > 0.48) {
                const wCh = matTile % 2 === 0 ? ":" : "'";
                writeCell(col, row, wCh, matTone.r, matTone.g, matTone.b, 97.6);
              }
            }
          }
          break;
        }

        case "ground_scatter": {
          const gc = resolveColorSlot(pal, layer.colorSlot ?? "ground");
          for (const sp of this.specks) {
            const col = Math.floor(sp.x * cols);
            const row = Math.floor((horizonY + sp.z * (0.88 - horizonY)) * rows);
            const ch = weather.kind === "snow" ? (sp.ch === "." ? "*" : ".") : sp.ch;
            const colRgb = weather.kind === "snow" && pal.isDark ? pal.celestial : gc;
            writeCell(col, row, ch, colRgb.r, colRgb.g, colRgb.b, 96);
          }
          const cover = weather.kind === "snow" ? 0.45 : 1;
          const flower = pal.monoMid;
          const glyphs = layer.glyphs && layer.glyphs.length > 0 ? layer.glyphs : ["'", '"', ".", ","];
          const accGlyph = layer.accentGlyph ?? "*";
          const accChance = layer.accentChance ?? 0.06;
          const lastRow = Math.floor(rows * 0.9);
          for (let row = horizonRow + 1; row < lastRow; row++) {
            const ny = (row / rows - horizonY) / Math.max(0.05, 0.9 - horizonY);
            if (ny <= 0) continue;
            const density =
              ((layer.densityFar ?? 0.006) + Math.pow(ny, 1.25) * (layer.densityNear ?? 0.055)) *
              cover;
            for (let col = 0; col < cols; col++) {
              if (hashCell(col, row) > density) continue;
              const r = hashCell(col + 37, row + 19);
              const ch =
                r > 1 - accChance
                  ? accGlyph
                  : glyphs[Math.min(glyphs.length - 1, Math.floor(r * glyphs.length))];
              const tint = ch === accGlyph ? flower : gc;
              writeCell(col, row, ch, tint.r, tint.g, tint.b, 96);
            }
          }
          break;
        }

        case "horizon_line": {
          const step = Math.max(1, layer.step ?? 2);
          const glyph = (layer.glyph ?? "-")[0] ?? "-";
          const lc = resolveColorSlot(pal, layer.colorSlot ?? "monoMuted");
          for (let col = 1; col < cols - 1; col += step) {
            writeCell(col, horizonRow, glyph, lc.r, lc.g, lc.b, 96.5);
          }
          break;
        }

        case "motes": {
          const allowed = !layer.themes || layer.themes.includes(theme);
          if (!allowed) break;
          if (layer.drift === "firefly" && weather.kind === "rain") break;
          const count = Math.min(this.fireflies.length, layer.count ?? 9);
          const glyphs = layer.glyphs && layer.glyphs.length > 0 ? layer.glyphs : ["*", "."];
          const mc = resolveColorSlot(pal, layer.colorSlot ?? "mote");
          const [y0, y1] = layer.yRange ?? [0.46, 0.84];
          const spdMul = layer.speed ?? 1.0;

          for (let i = 0; i < count; i++) {
            const ff = this.fireflies[i];
            let fx: number;
            let fy: number;
            let intensity = 1;

            if (layer.drift === "bubble") {
              fx = ff.x + Math.sin(elapsed * 1.4 * ff.speed + ff.phase) * 0.018;
              const span = Math.max(0.1, y1 - y0);
              fy = y1 - ((ff.y + elapsed * 0.14 * spdMul * ff.speed) % span);
            } else if (layer.drift === "dust" || layer.drift === "petal") {
              fx = (ff.x + elapsed * 0.03 * spdMul * ff.speed) % 1;
              fy = y0 + ((ff.y + elapsed * 0.02 * spdMul) % Math.max(0.1, y1 - y0));
              intensity = 0.65 + 0.35 * Math.sin(elapsed + ff.phase);
            } else {
              const pulse = 0.5 + 0.5 * Math.sin(elapsed * 1.15 * ff.speed + ff.phase);
              if (pulse < 0.35) continue;
              fx = ff.x + Math.sin(elapsed * 0.26 * ff.speed + ff.phase) * 0.032;
              fy = y0 + (ff.y % Math.max(0.1, y1 - y0)) + Math.cos(elapsed * 0.34 * ff.speed + ff.phase) * 0.018;
              intensity = pulse;
            }
            const col = Math.round(fx * cols);
            const row = Math.round(fy * rows);
            const ch = glyphs[intensity > 0.76 ? 0 : Math.min(glyphs.length - 1, 1)];
            writeCell(
              col,
              row,
              ch,
              Math.round(mc.r * intensity),
              Math.round(mc.g * intensity),
              Math.round(mc.b * intensity),
              90,
            );
          }
          break;
        }

        case "precipitation": {
          if (this.snowPatches.length > 0) {
            const snowFresh = pal.isDark ? pal.celestial : pal.monoMid;
            const snowMelting = pal.isDark ? pal.celestialGlow : pal.monoMuted;
            for (const p of this.snowPatches) {
              const col = Math.floor(p.x * cols);
              const row = Math.floor((horizonY + p.z * (0.9 - horizonY)) * rows);
              if (p.age < p.holdDur) {
                writeCell(col, row, p.ch, snowFresh.r, snowFresh.g, snowFresh.b, 91);
              } else {
                const meltT = (p.age - p.holdDur) / Math.max(0.01, p.meltDur);
                const ch = meltT < 0.35 ? ":" : meltT < 0.72 ? "." : "'";
                writeCell(col, row, ch, snowMelting.r, snowMelting.g, snowMelting.b, 92);
              }
            }
          }
          if (this.rainRipples.length > 0) {
            const ripCol = pal.isDark ? pal.celestialGlow : pal.cloudShade;
            for (const r of this.rainRipples) {
              const t = r.age / Math.max(0.01, r.maxAge);
              const col = Math.floor(r.x * cols);
              const row = Math.floor((horizonY + r.z * (0.88 - horizonY)) * rows);
              const ch = t < 0.3 ? "." : t < 0.68 ? "o" : "~";
              writeCell(col, row, ch, ripCol.r, ripCol.g, ripCol.b, 89);
            }
          }
          if (weather.kind === "rain") {
            const rainCol = pal.isDark ? pal.celestialGlow : pal.cloudShade;
            const dropCount = Math.max(10, Math.round(cols * 0.14));
            for (let i = 0; i < dropCount; i++) {
              const seed = (i * 2654435761) >>> 0;
              const speed = 0.3 + ((seed & 63) / 63) * 0.18;
              const x0 = ((seed >>> 6) & 1023) / 1024;
              const y0 = ((seed >>> 16) & 1023) / 1024;
              const fall = (y0 + elapsed * speed) % 1;
              const col = Math.floor(((x0 - fall * 0.06 + 1) % 1) * cols);
              const row = Math.floor(fall * rows);
              const isFront = i % 5 === 0;
              writeCell(col, row, isFront ? "/" : "'", rainCol.r, rainCol.g, rainCol.b, isFront ? 4 : 88);
            }
          } else if (weather.kind === "snow") {
            const snowCol = pal.isDark ? pal.celestial : pal.monoMid;
            const flakeCount = Math.max(16, Math.round(cols * 0.24));
            for (let i = 0; i < flakeCount; i++) {
              const seed = (i * 1597334677) >>> 0;
              const speed = 0.065 + ((seed & 63) / 63) * 0.05;
              const x0 = ((seed >>> 6) & 1023) / 1024;
              const y0 = ((seed >>> 16) & 1023) / 1024;
              const phase = ((seed >>> 24) & 255) / 40;
              const fall = (y0 + elapsed * speed) % 1;
              const sway = Math.sin(elapsed * 0.65 + phase) * 0.026;
              const col = Math.floor(((x0 + sway + 1) % 1) * cols);
              const row = Math.floor(fall * rows);
              const isFront = i % 4 === 0;
              const ch = isFront ? "*" : i % 3 === 0 ? "+" : ".";
              writeCell(col, row, ch, snowCol.r, snowCol.g, snowCol.b, isFront ? 4 : 88);
            }
          }
          break;
        }

        case "ascii_props": {
          for (const item of layer.items) {
            if (item.themes && !item.themes.includes(theme)) continue;
            const pc = resolveColorSlot(pal, item.colorSlot ?? "monoMid");
            const h = item.lines.length;
            const maxW = item.lines.reduce((m, s) => Math.max(m, s.length), 0);
            const baseCol = Math.round(item.x * cols - maxW * 0.5);
            const rawRow = Math.round(item.y * rows);
            const topRow =
              item.anchor === "top"
                ? rawRow
                : item.anchor === "center"
                  ? rawRow - Math.floor(h * 0.5)
                  : rawRow - h;
            const depth = item.foreground
              ? (item.depth ?? 3.2)
              : item.z !== undefined
                ? depthForZ(item.z) + 2.8
                : (item.depth ?? 86);
            for (let r = 0; r < h; r++) {
              const line = item.lines[r];
              for (let c = 0; c < line.length; c++) {
                const ch = line[c];
                if (ch !== " ") {
                  writeCell(baseCol + c, topRow + r, ch, pc.r, pc.g, pc.b, depth);
                }
              }
            }
          }
          break;
        }
      }
    }
  }

  destroy(): void {
    this.destroyed = true;
  }
}

function rowRgbOr(c: RGB): number {
  return c.b;
}

function lerpRgbDensity(
  top: number,
  bot: number,
  ny: number,
  timeTheme?: ResolvedTheme,
): number {
  if (!timeTheme) return top + (bot - top) * ny;
  if (timeTheme === "day") return 0.58 * Math.pow(1 - ny, 0.72) + 0.08;
  if (timeTheme === "morning") {
    return ny < 0.45
      ? 0.42 * (1 - ny * 1.3) + 0.08
      : 0.1 + Math.pow((ny - 0.45) / 0.55, 1.15) * 0.44;
  }
  if (timeTheme === "sunset") return 0.08 + Math.pow(ny, 1.35) * 0.65;
  if (timeTheme === "night") return ny > 0.45 ? Math.pow((ny - 0.45) / 0.55, 1.35) * 0.28 : 0;
  return top + (bot - top) * ny;
}
