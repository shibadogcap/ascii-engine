import { registerAnimalSpec } from "./animalLoader";
import { registerBackgroundSpec } from "./backgroundLoader";
import type { ZooPackV1 } from "./types";
import { validateZooPack } from "./validate";

export function registerZooPack(rawPack: unknown): {
  animals: string[];
  backgrounds: string[];
} {
  const res = validateZooPack(rawPack);
  if (!res.ok || !res.value) {
    throw new Error(`Invalid ZooPackV1:\n- ${res.errors.join("\n- ")}`);
  }
  const pack: ZooPackV1 = res.value;
  const animals: string[] = [];
  const backgrounds: string[] = [];
  for (const bg of pack.backgrounds) {
    registerBackgroundSpec(bg);
    backgrounds.push(bg.id);
  }
  for (const animal of pack.animals) {
    registerAnimalSpec(animal);
    animals.push(animal.id);
  }
  return { animals, backgrounds };
}
