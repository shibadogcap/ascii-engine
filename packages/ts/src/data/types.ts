import type { RGB } from "../core/math";
import type { ResolvedTheme, SceneTheme } from "../env/astronomy";

export type Vec2Tuple = readonly [number, number];
export type Vec3Tuple = readonly [number, number, number];
export type RgbTuple = readonly [number, number, number];

export type LocomotionKind = "quadruped" | "biped" | "swim" | "hover";
export type JointName = "hip" | "waist" | "chest" | "neckMid" | "head" | "tailBase";

export interface LocalizedLabel {
  en: string;
  ja?: string;
}

export interface JointRefPoint {
  joint?: JointName;
  offset?: Vec3Tuple;
}

export type BodyPointSpec = Vec3Tuple | JointRefPoint;

export interface SdfCarveSpec {
  shape: "ellipsoid" | "sphere";
  center: Vec3Tuple;
  radii?: Vec3Tuple;
  radius?: number;
}

export interface SdfPartSpec {
  id: string;
  space: "body" | "head" | "ear";
  shape: "round_cone" | "capsule" | "ellipsoid" | "sphere";
  op: "smin" | "union";
  k?: number;
  mirrorZ?: boolean;
  when?: "always" | "tongue" | "not_nap";
  a?: BodyPointSpec;
  b?: BodyPointSpec;
  dynamicB?: Vec3Tuple;
  ra?: number;
  rb?: number;
  r?: number;
  center?: BodyPointSpec;
  radii?: Vec3Tuple;
  radius?: number;
  scale?: Vec3Tuple;
  pivot?: Vec3Tuple;
  carve?: SdfCarveSpec;
}

export interface TailSpec {
  kind: "none" | "curled" | "s_curve" | "fan_fin" | "plume" | "stub";
  segments?: number;
  radiusStart?: number;
  radiusEnd?: number;
  blendK?: number;
  // Curled tail params
  curlRadiusX?: number;
  curlRadiusY?: number;
  centerOffsetX?: number;
  centerOffsetY?: number;
  startAngle?: number;
  sweepAngle?: number;
  shrinkRate?: number;
  napCurl?: number;
  basePitch?: number;
  wagZAmp?: number;
  wagZBias?: number;
  boundR2?: number;
  // S-curve tail params
  baseLift?: number;
  napFloorCurl?: boolean;
  // Fan fin / plume / stub params
  length?: number;
  spreadY?: number;
  fanRays?: number;
  archHeight?: number;
  swayAmp?: number;
}

export interface QuadrupedRigSpec {
  sockets: readonly [Vec2Tuple, Vec2Tuple, Vec2Tuple, Vec2Tuple];
  frontRootOffset: Vec3Tuple;
  hindRootOffset: Vec3Tuple;
  frontLengths: readonly [number, number];
  frontMinMidY?: number;
  hindLengths: {
    femurStand: number;
    femurFold: number;
    tibia: number;
    metatarsal: number;
  };
  gait?: {
    trotThreshold?: number;
    trotBlendWidth?: number;
    walkSwingDuty?: number;
    trotSwingDuty?: number;
    minFootTravel?: number;
    maxFootTravel?: number;
    footTravelSpeedGain?: number;
    maxReachAhead?: number;
    frontReachBonus?: number;
    minLift?: number;
    maxLift?: number;
    liftMaxSpeed?: number;
    tetherRadius?: number;
    mode?: "walk" | "gallop" | "bound";
    gallopThreshold?: number;
    boundCycleSec?: number;
    boundHeight?: number;
    boundPitchAmp?: number;
    boundCrouch?: number;
    boundLeadLag?: number;
    boundFlightDuty?: number;
    boundStride?: number;
    boundSpineFlex?: number;
  };
  legRadii: {
    frontUpper: readonly [number, number];
    frontLower: readonly [number, number];
    hindUpper: readonly [number, number];
    hindMid: readonly [number, number];
    hindLower: readonly [number, number];
    paw: Vec3Tuple;
    pawForwardOffset: number;
    blendK: number;
    hideOnNap?: boolean;
  };
  sitFrontX?: number;
  sitHindX?: number;
  napFrontX?: number;
  napHindX?: number;
  stretchFrontX?: number;
  stretchHindX?: number;
}

export interface BipedRigSpec {
  stanceZ: number;
  hipOffset: Vec2Tuple;
  stepStride: number;
  stepLift: number;
  waddleRoll?: number;
  legRadii: readonly [number, number];
  foot: Vec3Tuple;
  footForwardOffset?: number;
  blendK?: number;
  hideOnNap?: boolean;
  wing?: {
    rootOffset: Vec3Tuple;
    tipOffset: Vec3Tuple;
    ra: number;
    rb: number;
    flapFreq?: number;
    flapAmp?: number;
    blendK?: number;
  };
}

export interface SwimFinSpec {
  attach: JointName;
  a: Vec3Tuple;
  b: Vec3Tuple;
  ra: number;
  rb: number;
  mirrorZ?: boolean;
  blendK?: number;
  waveAmp?: number;
}

export interface SwimRigSpec {
  baseAltitude: number;
  bobAmp: number;
  bobFreq: number;
  undulateFreq: number;
  undulateAmp: number;
  depthRange?: Vec2Tuple;
  verticalSpeed?: number;
  pitchGain?: number;
  bankGain?: number;
  fins?: SwimFinSpec[];
}

export interface HoverRigSpec {
  baseAltitude: number;
  bobAmp: number;
  bobFreq: number;
  wingFlapFreq: number;
  wingFlapAmp: number;
  flightAltitudeRange?: Vec2Tuple;
  verticalSpeed?: number;
  glideThreshold?: number;
  pitchGain?: number;
  bankGain?: number;
  canPerch?: boolean;
  foldedWingTip?: Vec3Tuple;
  glideBoost?: number;
  wing?: {
    rootOffset: Vec3Tuple;
    tipOffset: Vec3Tuple;
    ra: number;
    rb: number;
    blendK?: number;
  };
  perchLegs?: {
    stanceZ: number;
    hipOffset: Vec2Tuple;
    legRadii: readonly [number, number];
    foot: Vec3Tuple;
  };
}

export interface PoseTargetSpec {
  hip?: Vec2Tuple;
  chest?: Vec2Tuple;
  head?: Vec2Tuple;
  headPitch?: number;
  bobFreq?: number;
  bobAmp?: number;
  eye?: "open" | "happy" | "sleep" | "blink";
  earTiltDelta?: number;
  tailLiftDelta?: number;
}

export interface MaterialSlotSpec {
  name: string;
  isPrimary?: boolean;
  isInk?: boolean;
  tonalDark?: number;
  tonalLight?: number;
}

export interface FaceMaterialsSpec {
  nose?: {
    material: string;
    center: Vec3Tuple;
    radii: Vec3Tuple;
  };
  eyes?: {
    material: string;
    center: Vec3Tuple;
    radii: Vec3Tuple;
    iris?: {
      material: string;
      center: Vec3Tuple;
      radii: Vec3Tuple;
    };
    happyArch?: {
      x: number;
      y: number;
      curve: number;
      halfW: number;
      thick: number;
      minZ: number;
      material?: string;
    };
    closedLine?: {
      x: number;
      y: number;
      halfW: number;
      thick: number;
      minZ: number;
      material?: string;
    };
  };
  mouth?: {
    material?: string;
    xRange: Vec2Tuple;
    yBase: number;
    slope?: number;
    xRef?: number;
    thick: number;
    zRange: Vec2Tuple;
  };
  brow?: {
    material: string;
    center: Vec3Tuple;
    radius: number;
    radiusOverrides?: Record<string, number>;
    yScale?: number;
  };
  earInner?: {
    material: string;
    pivot: Vec3Tuple;
    yRange: Vec2Tuple;
    minX: number;
    maxAbsZ: number;
  };
}

export type MarkingRuleSpec =
  | {
      kind: "head_plane";
      variants?: string[];
      material: string;
      minX?: number;
      maxX?: number;
      yCut: number;
      ySlope?: number;
      xRef?: number;
      below?: boolean;
    }
  | {
      kind: "head_region";
      variants?: string[];
      material: string;
      minX?: number;
      maxX?: number;
      minY?: number;
      maxY?: number;
      minZ?: number;
      maxZ?: number;
      absZ?: boolean;
    }
  | {
      kind: "paws";
      variants?: string[];
      material: string;
      maxY: number;
      maxNap?: number;
    }
  | {
      kind: "chest_front";
      variants?: string[];
      material: string;
      chestXOffset: number;
      headYMargin: number;
      minY: number;
    }
  | {
      kind: "belly";
      variants?: string[];
      material: string;
      hipXMargin: number;
      chestXMargin: number;
      belowSpine: number;
    }
  | {
      kind: "tail_outer";
      variants?: string[];
      material: string;
      minBaseDist: number;
      outerRadiusScale: number;
    }
  | {
      kind: "tail_segment";
      variants?: string[];
      material: string;
      minT?: number;
      maxT?: number;
      surfaceMargin?: number;
    }
  | {
      kind: "stripe_sin";
      variants?: string[];
      space?: "body" | "head";
      material: string;
      freqX?: number;
      freqY?: number;
      freqZ?: number;
      absZ?: boolean;
      phase?: number;
      threshold: number;
      minX?: number;
      maxX?: number;
      minY?: number;
      maxY?: number;
    }
  | {
      kind: "sphere_patch";
      variants?: string[];
      material: string;
      joint: JointName;
      offset: Vec3Tuple;
      radius: number;
      ignoreZ?: boolean;
    }
  | {
      kind: "ellipsoid_region";
      variants?: string[];
      space?: "body" | "head";
      joint?: JointName;
      material: string;
      center: Vec3Tuple;
      radii: Vec3Tuple;
      mirrorZ?: boolean;
    };

export interface AquaticModeSpec {
  swimSpeed?: Vec2Tuple;
  swimZoomiesSpeed?: number;
  verticalSpeed?: number;
  pitchGain?: number;
  bankGain?: number;
  swimPose?: PoseTargetSpec;
  wingStrokeFreq?: number;
  wingStrokeAmp?: number;
  undulateFreq?: number;
  undulateAmp?: number;
  trailLegs?: boolean;
  preferWater?: number;
}

export interface VariantPartOverride {
  hidden?: boolean;
  a?: Vec3Tuple;
  b?: Vec3Tuple;
  ra?: number;
  rb?: number;
  r?: number;
  center?: Vec3Tuple;
  radii?: Vec3Tuple;
  radius?: number;
  scale?: Vec3Tuple;
  pivot?: Vec3Tuple;
  k?: number;
}

export interface VariantSpec {
  label: LocalizedLabel;
  palettes: {
    day: Record<string, RgbTuple>;
    morning?: Record<string, RgbTuple>;
    sunset?: Record<string, RgbTuple>;
    night?: Record<string, RgbTuple>;
    light?: Record<string, RgbTuple>;
  };
  sizeScale?: number;
  partOverrides?: Record<string, VariantPartOverride>;
  extraParts?: SdfPartSpec[];
  faceOverrides?: Partial<FaceMaterialsSpec>;
  tailOverride?: Partial<TailSpec>;
}

export interface BehaviorSpec {
  default?: string;
  supported?: string[];
  cruiseSpeed?: Vec2Tuple;
  zoomiesSpeed?: number;
  paceVariation?: number;
  burstChance?: number;
  minTurnRadius?: number;
  canPerch?: boolean;
  perchChance?: number;
  maxPerchLift?: number;
  ballReaction?: "fetch" | "bat" | "curious" | "flee" | "ignore";
  petGlyphs?: string[];
  voiceGlyph?: string;
  sleepGlyph?: string;
  dayWeights?: Partial<Record<"morning" | "day" | "sunset" | "night", Record<string, number>>>;
}

export interface AnimalSpecV1 {
  schemaVersion: 1;
  id: string;
  label: LocalizedLabel;
  description?: string;
  locomotion: LocomotionKind;
  defaultSize?: number;
  defaultVariant: string;
  bounds?: {
    boundRadius?: number;
    midY?: number;
    napMidYDrop?: number;
    hitRadius?: number;
    overlapRadius?: number;
    shadow?: {
      enabled?: boolean;
      rxMin?: number;
      rxSpan?: number;
      ryMin?: number;
      rySpan?: number;
    };
  };
  accessories?: {
    collar?: {
      enabledByDefault?: boolean;
      material?: string;
      bellMaterial?: string;
      radius?: number;
      halfWidth?: number;
      bellRadius?: number;
      bellOffset?: number;
      maxBoundDist2?: number;
    };
  };
  rig: {
    pawY?: number;
    spine: {
      hip: Vec2Tuple;
      chest: Vec2Tuple;
      head: Vec2Tuple;
      waistArch?: number;
      neckT?: number;
      tailBaseOffset?: Vec2Tuple;
      bendHipZ?: number;
      bendWaistZ?: number;
      bendChestZ?: number;
      bendHeadZ?: number;
      headYawScale?: number;
      baseHeadPitch?: number;
      breathFreq?: number;
      napBreathFreq?: number;
      breathAmp?: number;
    };
    quadruped?: QuadrupedRigSpec;
    biped?: BipedRigSpec;
    swim?: SwimRigSpec;
    hover?: HoverRigSpec;
    aquatic?: AquaticModeSpec;
    poses?: Record<string, PoseTargetSpec>;
  };
  geometry: {
    headBoundR2?: number;
    headBlendK?: number;
    parts: SdfPartSpec[];
    tail?: TailSpec;
  };
  materials: {
    slots: MaterialSlotSpec[];
    face?: FaceMaterialsSpec;
    markings?: MarkingRuleSpec[];
  };
  variants: Record<string, VariantSpec>;
  behavior?: BehaviorSpec;
}

export interface BackgroundThemeColorsSpec {
  isDark: boolean;
  background: string;
  skyTop?: RgbTuple;
  skyMid?: RgbTuple;
  skyHorizon?: RgbTuple;
  lightDir?: Vec3Tuple;
  rimColor?: RgbTuple;
  rimStrength?: number;
  monoInk: RgbTuple;
  monoMid?: RgbTuple;
  monoMuted?: RgbTuple;
  monoAccent?: RgbTuple;
  cloudLight?: RgbTuple;
  cloudShade?: RgbTuple;
  celestial?: RgbTuple;
  celestialGlow?: RgbTuple;
  accentFar?: RgbTuple;
  accentNear?: RgbTuple;
  ground?: RgbTuple;
  mote?: RgbTuple;
  shadow?: RgbTuple;
  ball?: RgbTuple;
}

export interface HillCurveSpec {
  base: number;
  amp1: number;
  freq1: number;
  phase1: number;
  amp2: number;
  freq2: number;
  phase2: number;
}

export type BackgroundLayerSpec =
  | {
      type: "sky_gradient";
      useTimeCurves?: boolean;
      densityTop?: number;
      densityBottom?: number;
    }
  | {
      type: "stars";
      count?: number;
      shootingStar?: boolean;
      themes?: ResolvedTheme[];
    }
  | {
      type: "celestial";
      sun?: boolean;
      moon?: boolean;
      fixedSun?: Vec2Tuple;
      fixedMoon?: Vec2Tuple;
    }
  | {
      type: "clouds";
      stretch?: number;
      thresholdOffset?: number;
    }
  | {
      type: "hills";
      far: HillCurveSpec;
      near?: HillCurveSpec;
      crestGlyphs?: readonly [string, string];
      fillFar?: string;
      fillNear?: readonly [string, string];
    }
  | {
      type: "water_surface";
      surfaceY?: number;
      waveAmp?: number;
      waveFreq?: number;
      causticRays?: boolean;
      rayCount?: number;
      colorSlot?: string;
    }
  | {
      type: "seaweed";
      strands: Array<{
        x: number;
        height: number;
        swayFreq?: number;
        swayAmp?: number;
        phase?: number;
        glyphs?: readonly [string, string];
        z?: number;
        foreground?: boolean;
        depth?: number;
      }>;
      colorSlot?: string;
    }
  | {
      type: "room_frame";
      wallBottomY?: number;
      floorPattern?: "tatami" | "wood" | "tile" | "plain";
      window?: {
        x0: number;
        x1: number;
        y0: number;
        y1: number;
        mullions?: boolean;
        showSky?: boolean;
      };
    }
  | {
      type: "ground_scatter";
      densityFar?: number;
      densityNear?: number;
      glyphs?: string[];
      accentGlyph?: string;
      accentChance?: number;
      colorSlot?: string;
    }
  | {
      type: "horizon_line";
      glyph?: string;
      step?: number;
      colorSlot?: string;
    }
  | {
      type: "motes";
      count?: number;
      glyphs?: string[];
      themes?: ResolvedTheme[];
      yRange?: Vec2Tuple;
      drift?: "firefly" | "bubble" | "dust" | "petal" | "snow_ambient";
      speed?: number;
      colorSlot?: string;
    }
  | {
      type: "precipitation";
    }
  | {
      type: "tank_frame";
      hoodHeightY?: number;
      wallBottomY?: number;
      rockSilhouette?: boolean;
      causticRays?: boolean;
      causticBed?: boolean;
      rayCount?: number;
      glassSheen?: boolean;
    }
  | {
      type: "shoreline";
      foamGlyphs?: readonly [string, string];
      causticBed?: boolean;
      bankSlopeRows?: number;
      ripples?: boolean;
    }
  | {
      type: "ascii_props";
      items: Array<{
        x: number;
        y: number;
        anchor?: "bottom" | "center" | "top";
        lines: string[];
        colorSlot?: string;
        depth?: number;
        z?: number;
        foreground?: boolean;
        themes?: ResolvedTheme[];
      }>;
    };

export interface StagePerchSpec {
  id: string;
  x: number;
  z: number;
  y: number;
  width?: number;
  kinds?: Array<"bird" | "jump" | "any">;
}

export interface WaterZoneSpec {
  mode: "all" | "front";
  surfaceY: number;
  shoreZ?: number;
  shoreWaveAmp?: number;
  shoreWaveFreq?: number;
  depthRange?: Vec2Tuple;
}

export interface BackgroundSpecV1 {
  schemaVersion: 1;
  id: string;
  label: LocalizedLabel;
  description?: string;
  space: {
    kind: "perspective_ground" | "open_volume";
    horizonY: number;
    floorBottomY: number;
    perspPow: number;
    scaleRange?: Vec2Tuple;
    water?: WaterZoneSpec;
    perches?: StagePerchSpec[];
  };
  astronomy?: {
    enabled: boolean;
    defaultLat?: number;
    defaultLon?: number;
    defaultTzOffsetMin?: number;
    locationLabel?: string;
  };
  weather?: {
    enabled: boolean;
    default?: "auto" | "clear" | "cloudy" | "rain" | "snow";
  };
  defaultTheme?: SceneTheme;
  themes: {
    day: BackgroundThemeColorsSpec;
    morning?: BackgroundThemeColorsSpec;
    sunset?: BackgroundThemeColorsSpec;
    night?: BackgroundThemeColorsSpec;
    light?: BackgroundThemeColorsSpec;
  };
  layers: BackgroundLayerSpec[];
}

export interface ZooPackV1 {
  schemaVersion: 1;
  animals: AnimalSpecV1[];
  backgrounds: BackgroundSpecV1[];
}

export interface ResolvedPaletteRgb {
  isDark: boolean;
  background: string;
  skyTop: RGB;
  skyMid: RGB;
  skyHorizon: RGB;
  lightDir: readonly [number, number, number];
  rimColor: RGB;
  rimStrength: number;
  monoInk: RGB;
  monoMid: RGB;
  monoMuted: RGB;
  monoAccent: RGB;
  cloudLight: RGB;
  cloudShade: RGB;
  celestial: RGB;
  celestialGlow: RGB;
  accentFar: RGB;
  accentNear: RGB;
  ground: RGB;
  mote: RGB;
  shadow: RGB;
  ball: RGB;
}
