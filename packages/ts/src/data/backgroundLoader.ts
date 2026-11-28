import { type BackgroundDefinition, registerBackground } from "../core/background";
import { type DataBackgroundOptions, DataSceneBackground } from "./backgroundRuntime";
import type { BackgroundSpecV1 } from "./types";
import { assertBackgroundSpec } from "./validate";

export function createBackgroundFromSpec(
  rawSpec: BackgroundSpecV1,
): BackgroundDefinition<DataBackgroundOptions> {
  const spec = assertBackgroundSpec(rawSpec);
  const label = spec.label.ja ? `${spec.label.en} / ${spec.label.ja}` : spec.label.en;
  return {
    id: spec.id,
    label,
    create(options, rng) {
      return new DataSceneBackground(spec, options, rng);
    },
  };
}

export function registerBackgroundSpec(
  rawSpec: BackgroundSpecV1,
): BackgroundDefinition<DataBackgroundOptions> {
  const def = createBackgroundFromSpec(rawSpec);
  registerBackground(def);
  return def;
}
