import type { BackgroundDefinition, SceneBackground } from "./core/background";
import type {
  CharacterCastItem,
  CharacterRenderStyle,
  CharacterSpeciesDefinition,
} from "./core/character";
import type { DayPhase, SceneLighting, SceneSpace } from "./core/scene";
import type {
  BackgroundStyle,
  GeoLocation,
  ResolvedTheme,
  SceneTheme,
  SkyAstronomy,
} from "./env/astronomy";
import type { WeatherOption, WeatherSnapshot } from "./env/weather";

export type {
  BackgroundStyle,
  CharacterCastItem,
  CharacterRenderStyle,
  DayPhase,
  GeoLocation,
  ResolvedTheme,
  SceneLighting,
  SceneSpace,
  SceneTheme,
  SkyAstronomy,
  WeatherOption,
  WeatherSnapshot,
};

export type ShibaTheme = SceneTheme;
export type ShibaStage = CharacterRenderStyle;
export type ShibaStyle = CharacterRenderStyle;
export type ShibaCoat = string;
export type ShibaBehavior = string;

export interface ShibaCastItem extends CharacterCastItem {
  coat?: string;
}

export interface SceneEngineOptions {
  species?: string;
  variant?: string;
  coat?: string;
  background?: string;
  backgroundOptions?: Record<string, unknown>;
  cast?: CharacterCastItem[];
  theme?: SceneTheme;
  time?: Date | string | number;
  location?: GeoLocation;
  weather?: WeatherOption;
  characterStyle?: CharacterRenderStyle;
  shibaStyle?: ShibaStyle;
  stage?: ShibaStage;
  bgStyle?: BackgroundStyle;
  pointer?: boolean;
  still?: boolean;
  contain?: boolean;
  environment?: boolean;
  cellHeight?: number | "auto";
  width?: number;
  height?: number;
  dpr?: number;
  maxFps?: number;
  pauseWhenHidden?: boolean;
  respectReducedMotion?: boolean;
  contrast?: number;
  fontFamily?: string;
  seed?: number;
}

export type ShibaEngineOptions = SceneEngineOptions;

export interface HeadlessSceneOptions extends SceneEngineOptions {
  cols?: number;
  rows?: number;
  cellW?: number;
  cellH?: number;
  size?: number;
  behavior?: string;
  heading?: number;
}

export interface SceneController {
  setSpecies(species: string, variant?: string): void;
  getSpecies(): string;
  listSpecies(): ReadonlyArray<CharacterSpeciesDefinition>;
  setVariant(variant: string): void;
  setCharacterStyle(style: CharacterRenderStyle): void;
  setBackground(backgroundId: string, options?: Record<string, unknown>): void;
  getBackground(): SceneBackground;
  listBackgrounds(): ReadonlyArray<BackgroundDefinition>;

  setTheme(theme: SceneTheme): void;
  setTime(time: Date | string | number | null): void;
  getAstronomy(): SkyAstronomy;
  setWeather(weather: WeatherOption): void;
  getWeather(): WeatherSnapshot;
  refreshWeather(): Promise<WeatherSnapshot>;
  setShibaStyle(style: ShibaStyle): void;
  setBgStyle(style: BackgroundStyle): void;
  setStage(stage: ShibaStage): void;
  setCoat(coat: string): void;
  setCast(cast: CharacterCastItem[]): void;
  setCellHeight(cellHeight: number | "auto"): void;
  setSize(width?: number, height?: number): void;
  setEnvironment(enabled: boolean): void;
  setBehaviorAll(behavior: string): void;
  setHeadingAll(headingRad: number): void;
  setActorScaleAll(size: number): void;
  stepOnce(dt?: number): void;
  tossBall(normX?: number, normY?: number): void;
  petNearest(normX?: number, normY?: number): void;
  triggerVisitor(species?: string): void;
  toAsciiText(): string;
  toSvg(opts?: { fontSize?: number; title?: string }): string;
  pause(): void;
  resume(): void;
  destroy(): void;
}

export type ShibaController = SceneController;
