import { mountScene, SceneEngine } from "./core/engine";
import type { CharacterCastItem } from "./core/character";
import type { SceneController, SceneEngineOptions } from "./types";

// Core framework & extension APIs
export {
  createBackground,
  getBackgroundDefinition,
  listBackgrounds,
  registerBackground,
} from "./core/background";
export type {
  BackgroundDefinition,
  BackgroundRenderContext,
  BackgroundUpdateContext,
  SceneBackground,
} from "./core/background";

export {
  createCharacterActor,
  getCharacterSpecies,
  listCharacterSpecies,
  registerCharacter,
} from "./core/character";
export type {
  ActorBounds,
  ActorSocialState,
  CharacterActor,
  CharacterCastItem,
  CharacterLocomotion,
  CharacterRenderContext,
  CharacterRenderStyle,
  CharacterSpeciesDefinition,
  CharacterUpdateContext,
  CharacterWorldEvent,
  SocialPlayMode,
} from "./core/character";

export { CellGrid } from "./core/grid";
export type { CellWriter, ViewportMetrics } from "./core/grid";

export {
  angleDiff,
  clamp,
  createRng,
  lerp,
  lerpRgb,
  parseColorCss,
  rgb,
  smoothstep,
} from "./core/math";
export type { RGB, Vec3 } from "./core/math";

export { BallProp } from "./core/props";
export type { RollingBall } from "./core/props";

export {
  createQuadrupedFeet,
  DEFAULT_QUADRUPED_GAIT,
  solve2BoneXY,
  solveQuadrupedHindLeg,
  stepBicycleArc,
  updateQuadrupedFeet,
} from "./core/quadruped";
export type {
  BicycleBodyState,
  BicycleSteerInput,
  FootAnchor,
  FrontLegPose,
  HindLegPose,
  QuadrupedGaitParams,
  QuadrupedGaitState,
  QuadrupedHindLegParams,
} from "./core/quadruped";

export {
  createPerspectiveGroundSpace,
  DEFAULT_YARD_BOT_Y,
  DEFAULT_YARD_PERSP_POW,
  DEFAULT_YARD_TOP_Y,
} from "./core/scene";
export type {
  DayPhase,
  FloatingParticle,
  PerspectiveGroundSpaceOptions,
  PointerState,
  PropRenderContext,
  PropUpdateContext,
  SceneLighting,
  SceneProp,
  SceneSpace,
  ThemeBlendInfo,
  ThemeId,
} from "./core/scene";

export {
  CAM_COS_P,
  CAM_PITCH_RAD,
  CAM_SIN_P,
  computeSculptLighting,
  createRayHit,
  finalizeShadedColor,
  renderSdfActorToGrid,
  renderWireframeSkeleton,
  sdCapsule,
  sdEllipsoid,
  sdRoundCone,
  sdSphere,
  smin,
  traceSdfRay,
} from "./core/sdf";
export type {
  RayHit,
  RenderSdfActorParams,
  SculptLightingResult,
  SdfShadeResult,
  SdfVolume,
  SkeletonJoint,
  SkeletonSegment,
  SkeletonTransform,
} from "./core/sdf";

export {
  SAMPLE_CIRCLES,
  sampleSculptGlyph,
  SCULPT_RAMP,
  ShapeVectorMatcher,
} from "./core/shapeVectors";

export {
  createHeadlessScene,
  HeadlessScene,
  mountScene,
  parseQueryConfig,
  SceneEngine,
} from "./core/engine";

// Environmental sky/ephemeris & weather utilities
export {
  azimuthToJapanese,
  computeSkyAstronomy,
  getMoonAge,
  moonAgeToJapaneseName,
  resolveTheme,
  resolveTimeInput,
  TOKYO_LOCATION,
} from "./env/astronomy";
export type {
  CelestialPosition,
  GeoLocation,
  SkyAstronomy,
} from "./env/astronomy";

export {
  fetchLocationWeather,
  makeManualWeather,
  WEATHER_LABELS_JA,
  wmoCodeToWeatherKind,
} from "./env/weather";
export type {
  LocationWeatherForecast,
  WeatherKind,
  WeatherOption,
  WeatherSnapshot,
} from "./env/weather";

// Data-driven runtime & pack registration APIs
export { createAnimalSpeciesFromSpec, registerAnimalSpec } from "./data/animalLoader";
export { createBackgroundFromSpec, registerBackgroundSpec } from "./data/backgroundLoader";
export { registerZooPack } from "./data/pack";
export { DataCharacterActor } from "./data/rigRuntime";
export {
  buildDataAnimalSkeleton,
  classifyDataAnimalMaterial,
  DataAnimalSdfVolume,
  evalDataAnimalSDF,
  prepareDataAnimalSDF,
} from "./data/sdfRuntime";
export type {
  BipedLegPose,
  DataAnimalPose,
  PreparedDataAnimalSDF,
  WingPose,
} from "./data/sdfRuntime";
export { DataSceneBackground } from "./data/backgroundRuntime";
export type { DataBackgroundOptions } from "./data/backgroundRuntime";
export {
  assertAnimalSpec,
  assertBackgroundSpec,
  validateAnimalSpec,
  validateBackgroundSpec,
  validateZooPack,
} from "./data/validate";
export type { ValidationResult } from "./data/validate";
export type {
  AnimalSpecV1,
  BackgroundLayerSpec,
  BackgroundSpecV1,
  ZooPackV1,
} from "./data/types";

// Backward-compatible Shiba wrappers
export class ShibaEngine extends SceneEngine {
  constructor(
    canvas: HTMLCanvasElement,
    cast?: CharacterCastItem[],
    options: SceneEngineOptions = {},
  ) {
    super(canvas, cast, {
      species: "shiba",
      background: "outdoor",
      ...options,
    });
  }
}

export function mountShiba(
  canvas: HTMLCanvasElement,
  options: SceneEngineOptions & { cast?: CharacterCastItem[] } = {},
): SceneController {
  return mountScene(canvas, {
    species: "shiba",
    background: "outdoor",
    ...options,
  });
}

export type {
  BackgroundStyle,
  HeadlessSceneOptions,
  ResolvedTheme,
  SceneController,
  SceneEngineOptions,
  SceneTheme,
  ShibaBehavior,
  ShibaCastItem,
  ShibaCoat,
  ShibaController,
  ShibaEngineOptions,
  ShibaStage,
  ShibaStyle,
  ShibaTheme,
} from "./types";
