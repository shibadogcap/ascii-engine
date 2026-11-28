import type { CellWriter, ViewportMetrics } from "./grid";
import type { ShapeVectorMatcher } from "./shapeVectors";
import type {
  DayPhase,
  FloatingParticle,
  PointerState,
  SceneLighting,
  SceneProp,
  SceneSpace,
} from "./scene";

export type CharacterRenderStyle = "skeleton" | "silhouette" | "shaded" | "full";

export interface CharacterCastItem {
  species?: string;
  variant?: string;
  coat?: string;
  size?: number;
  behavior?: string;
  x?: number;
  lane?: number;
  facing?: 1 | -1;
  collar?: boolean;
  options?: Record<string, unknown>;
}

export interface ActorBounds {
  screenX: number;
  groundY: number;
  centerY?: number;
  scalePx: number;
  hitRadiusPx: number;
  overlapRadiusPx: number;
}

export type SocialPlayMode =
  | "none"
  | "greet"
  | "chase"
  | "flee"
  | "stroll"
  | "orbit"
  | "chill"
  | "leave";

export interface ActorSocialState {
  playMode: SocialPlayMode;
  playPartner: CharacterActor | null;
  playSign: 1 | -1;
  playAnchorX: number;
  playAnchorZ: number;
  exitX: number;
  visitorEntered: boolean;
}

export type CharacterWorldEvent =
  | {
      type: "prop_spawned";
      prop: SceneProp;
      dayPhase: DayPhase;
    }
  | {
      type: "pet";
      screenX: number;
      screenY: number;
      particles: FloatingParticle[];
    }
  | {
      type: "day_phase_changed";
      prev: DayPhase;
      next: DayPhase;
    };

export interface CharacterUpdateContext {
  dt: number;
  viewport: ViewportMetrics;
  space: SceneSpace;
  lighting: SceneLighting;
  dayPhase: DayPhase;
  contain: boolean;
  peers: ReadonlyArray<CharacterActor>;
  pointer: PointerState | null;
  props: ReadonlyArray<SceneProp>;
  particles: FloatingParticle[];
  rng: () => number;
}

export interface CharacterRenderContext {
  writeCell: CellWriter;
  viewport: ViewportMetrics;
  space: SceneSpace;
  lighting: SceneLighting;
  style: CharacterRenderStyle;
  matcher: ShapeVectorMatcher;
  contrast: number;
  laneDepthOffset: number;
}

export interface CharacterActor {
  readonly id: number;
  readonly species: string;
  variant: string;
  size: number;
  x: number;
  z: number;
  readonly heading?: number;
  readonly speed?: number;
  readonly activePerchId?: string | null;
  isVisitor: boolean;
  ignoreOverlap?: boolean;
  social?: ActorSocialState;
  update(ctx: CharacterUpdateContext): void;
  render(ctx: CharacterRenderContext): void;
  getBounds(viewport: ViewportMetrics, space: SceneSpace): ActorBounds;
  applyOverlapNudge?(
    dxNorm: number,
    dzNorm: number,
    viewport: ViewportMetrics,
    space: SceneSpace,
  ): void;
  setVariant(variant: string): void;
  setBehavior(behavior: string, duration?: number): void;
  snapStill?(): void;
  getPropAttachPoint?(
    propKind: string,
    viewport: ViewportMetrics,
    space: SceneSpace,
  ): { x: number; z: number; h: number } | null;
  onEvent?(event: CharacterWorldEvent): void;
}

export type CharacterLocomotion = "quadruped" | "biped" | "swim" | "hover" | "ground" | "air" | "water" | string;

export interface CharacterSpeciesDefinition {
  readonly id: string;
  readonly label: string;
  readonly defaultVariant: string;
  readonly variants: ReadonlyArray<string>;
  readonly behaviors: ReadonlyArray<string>;
  readonly locomotion: CharacterLocomotion;
  createActor(id: number, item: CharacterCastItem, rng: () => number): CharacterActor;
}

const characterRegistry = new Map<string, CharacterSpeciesDefinition>();

export function registerCharacter(def: CharacterSpeciesDefinition): void {
  characterRegistry.set(def.id, def);
}

export function getCharacterSpecies(id: string): CharacterSpeciesDefinition | undefined {
  return characterRegistry.get(id);
}

export function listCharacterSpecies(): ReadonlyArray<CharacterSpeciesDefinition> {
  return Array.from(characterRegistry.values());
}

export function createCharacterActor(
  speciesId: string,
  id: number,
  item: CharacterCastItem,
  rng: () => number,
): CharacterActor {
  const def = characterRegistry.get(speciesId);
  if (!def) {
    throw new Error(
      `Unknown character species "${speciesId}". Registered: ${Array.from(characterRegistry.keys()).join(", ") || "(none)"}`,
    );
  }
  return def.createActor(id, item, rng);
}
