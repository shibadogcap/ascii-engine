import { type CharacterSpeciesDefinition, registerCharacter } from "../core/character";
import { DataCharacterActor } from "./rigRuntime";
import type { AnimalSpecV1 } from "./types";
import { assertAnimalSpec } from "./validate";

export function createAnimalSpeciesFromSpec(rawSpec: AnimalSpecV1): CharacterSpeciesDefinition {
  const spec = assertAnimalSpec(rawSpec);
  const variants = Object.keys(spec.variants);
  const behaviors = spec.behavior?.supported ?? ["trot", "sit", "nap", "sniff", "stretch"];
  const label = spec.label.ja ? `${spec.label.en} / ${spec.label.ja}` : spec.label.en;

  return {
    id: spec.id,
    label,
    defaultVariant: spec.defaultVariant,
    variants,
    behaviors,
    locomotion: spec.locomotion,
    createActor(id, item, rng) {
      return new DataCharacterActor(spec, id, item, rng);
    },
  };
}

export function registerAnimalSpec(rawSpec: AnimalSpecV1): CharacterSpeciesDefinition {
  const def = createAnimalSpeciesFromSpec(rawSpec);
  registerCharacter(def);
  return def;
}
