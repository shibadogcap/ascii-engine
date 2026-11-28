import type { CellWriter, ViewportMetrics } from "./grid";
import type { DayPhase, SceneLighting, SceneSpace } from "./scene";

export interface BackgroundUpdateContext {
  dt: number;
  viewport: ViewportMetrics;
  still: boolean;
  rng: () => number;
  onDayPhaseTransition?: (prev: DayPhase, next: DayPhase) => void;
}

export interface BackgroundRenderContext {
  writeCell: CellWriter;
  viewport: ViewportMetrics;
  elapsed: number;
}

export interface SceneBackground {
  readonly id: string;
  update(ctx: BackgroundUpdateContext): void;
  render(ctx: BackgroundRenderContext): void;
  getLighting(): SceneLighting;
  getSpace(): SceneSpace;
  getDayPhase(): DayPhase;
  destroy?(): void;
}

export interface BackgroundDefinition<TOptions = Record<string, unknown>> {
  readonly id: string;
  readonly label: string;
  create(options: TOptions, rng: () => number): SceneBackground;
}

const backgroundRegistry = new Map<string, BackgroundDefinition<any>>();

export function registerBackground<TOptions = Record<string, unknown>>(
  def: BackgroundDefinition<TOptions>,
): void {
  backgroundRegistry.set(def.id, def);
}

export function getBackgroundDefinition(id: string): BackgroundDefinition | undefined {
  return backgroundRegistry.get(id);
}

export function listBackgrounds(): ReadonlyArray<BackgroundDefinition> {
  return Array.from(backgroundRegistry.values());
}

export function createBackground(
  id: string,
  options: Record<string, unknown>,
  rng: () => number,
): SceneBackground {
  const def = backgroundRegistry.get(id);
  if (!def) {
    throw new Error(
      `Unknown background plugin "${id}". Registered: ${Array.from(backgroundRegistry.keys()).join(", ") || "(none)"}`,
    );
  }
  return def.create(options, rng);
}
