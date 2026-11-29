import type { AnimalSpecV1, BackgroundSpecV1, ZooPackV1 } from "./types";

const ID_RE = /^[a-z0-9][a-z0-9_-]{0,31}$/;
const SLOT_RE = /^[a-zA-Z0-9_]{1,24}$/;
const HEX_COLOR_RE = /^#[0-9a-fA-F]{6}$/;
const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);

export interface ValidationResult<T> {
  ok: boolean;
  errors: string[];
  value?: T;
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function scanSafety(v: unknown, path: string, errors: string[], depth = 0): void {
  if (depth > 32) {
    errors.push(`${path}: nesting depth exceeds 32`);
    return;
  }
  if (typeof v === "number") {
    if (!Number.isFinite(v)) errors.push(`${path}: non-finite number`);
    return;
  }
  if (Array.isArray(v)) {
    for (let i = 0; i < v.length; i++) {
      scanSafety(v[i], `${path}[${i}]`, errors, depth + 1);
    }
    return;
  }
  if (isPlainObject(v)) {
    for (const key of Object.keys(v)) {
      if (FORBIDDEN_KEYS.has(key)) {
        errors.push(`${path}: forbidden property key "${key}"`);
        continue;
      }
      scanSafety(v[key], `${path}.${key}`, errors, depth + 1);
    }
  }
}

function checkNum(
  v: unknown,
  path: string,
  min: number,
  max: number,
  errors: string[],
): boolean {
  if (typeof v !== "number" || !Number.isFinite(v) || v < min || v > max) {
    errors.push(`${path}: expected number in [${min}, ${max}]`);
    return false;
  }
  return true;
}

function checkVec(
  v: unknown,
  len: number,
  path: string,
  errors: string[],
  min = -10,
  max = 10,
): boolean {
  if (!Array.isArray(v) || v.length !== len) {
    errors.push(`${path}: expected tuple of length ${len}`);
    return false;
  }
  let ok = true;
  for (let i = 0; i < len; i++) {
    if (!checkNum(v[i], `${path}[${i}]`, min, max, errors)) ok = false;
  }
  return ok;
}

function checkRgb(v: unknown, path: string, errors: string[]): boolean {
  if (!Array.isArray(v) || v.length !== 3) {
    errors.push(`${path}: expected [r, g, b]`);
    return false;
  }
  let ok = true;
  for (let i = 0; i < 3; i++) {
    const n = v[i];
    if (typeof n !== "number" || !Number.isFinite(n) || n < 0 || n > 255) {
      errors.push(`${path}[${i}]: expected number in [0, 255]`);
      ok = false;
    }
  }
  return ok;
}

export function validateAnimalSpec(raw: unknown): ValidationResult<AnimalSpecV1> {
  const errors: string[] = [];
  scanSafety(raw, "animal", errors);
  if (!isPlainObject(raw)) {
    return { ok: false, errors: ["animal: root must be a JSON object"] };
  }

  if (raw.schemaVersion !== 1) errors.push("animal.schemaVersion: must be 1");
  if (typeof raw.id !== "string" || !ID_RE.test(raw.id)) {
    errors.push("animal.id: must match ^[a-z0-9][a-z0-9_-]{0,31}$");
  }
  if (!isPlainObject(raw.label) || typeof raw.label.en !== "string" || !raw.label.en.trim()) {
    errors.push("animal.label.en: required non-empty string");
  }
  if (
    raw.locomotion !== "quadruped" &&
    raw.locomotion !== "biped" &&
    raw.locomotion !== "swim" &&
    raw.locomotion !== "hover"
  ) {
    errors.push("animal.locomotion: must be quadruped | biped | swim | hover");
  }
  if (raw.defaultSize !== undefined) {
    checkNum(raw.defaultSize, "animal.defaultSize", 0.2, 3.0, errors);
  }
  if (typeof raw.defaultVariant !== "string" || !ID_RE.test(raw.defaultVariant)) {
    errors.push("animal.defaultVariant: must match ^[a-z0-9][a-z0-9_-]{0,31}$");
  }

  if (!isPlainObject(raw.rig) || !isPlainObject(raw.rig.spine)) {
    errors.push("animal.rig.spine: required object");
  } else {
    checkVec(raw.rig.spine.hip, 2, "animal.rig.spine.hip", errors, -2, 2);
    checkVec(raw.rig.spine.chest, 2, "animal.rig.spine.chest", errors, -2, 2);
    checkVec(raw.rig.spine.head, 2, "animal.rig.spine.head", errors, -2, 3);
    if (isPlainObject(raw.rig.quadruped) && isPlainObject(raw.rig.quadruped.gait)) {
      const g = raw.rig.quadruped.gait;
      if (g.mode !== undefined && g.mode !== "walk" && g.mode !== "gallop" && g.mode !== "bound") {
        errors.push("animal.rig.quadruped.gait.mode: must be walk | gallop | bound");
      }
      if (g.gallopThreshold !== undefined) {
        checkNum(g.gallopThreshold, "animal.rig.quadruped.gait.gallopThreshold", 0.3, 4.0, errors);
      }
      if (g.boundCycleSec !== undefined) {
        checkNum(g.boundCycleSec, "animal.rig.quadruped.gait.boundCycleSec", 0.2, 2.0, errors);
      }
      if (g.boundHeight !== undefined) {
        checkNum(g.boundHeight, "animal.rig.quadruped.gait.boundHeight", 0.02, 1.5, errors);
      }
      if (g.boundPitchAmp !== undefined) {
        checkNum(g.boundPitchAmp, "animal.rig.quadruped.gait.boundPitchAmp", 0.0, 0.8, errors);
      }
      if (g.boundCrouch !== undefined) {
        checkNum(g.boundCrouch, "animal.rig.quadruped.gait.boundCrouch", 0.0, 0.2, errors);
      }
      if (g.boundLeadLag !== undefined) {
        checkNum(g.boundLeadLag, "animal.rig.quadruped.gait.boundLeadLag", 0.0, 0.35, errors);
      }
      if (g.boundFlightDuty !== undefined) {
        checkNum(g.boundFlightDuty, "animal.rig.quadruped.gait.boundFlightDuty", 0.25, 0.85, errors);
      }
      if (g.boundStride !== undefined) {
        checkNum(g.boundStride, "animal.rig.quadruped.gait.boundStride", 0.5, 2.2, errors);
      }
      if (g.boundSpineFlex !== undefined) {
        checkNum(g.boundSpineFlex, "animal.rig.quadruped.gait.boundSpineFlex", 0.0, 0.4, errors);
      }
    }
    if (isPlainObject(raw.rig.aquatic)) {
      const aq = raw.rig.aquatic;
      if (aq.swimSpeed !== undefined) checkVec(aq.swimSpeed, 2, "animal.rig.aquatic.swimSpeed", errors, 0.1, 6.0);
      if (aq.swimZoomiesSpeed !== undefined) checkNum(aq.swimZoomiesSpeed, "animal.rig.aquatic.swimZoomiesSpeed", 0.1, 8.0, errors);
      if (aq.verticalSpeed !== undefined) checkNum(aq.verticalSpeed, "animal.rig.aquatic.verticalSpeed", 0.01, 2.0, errors);
      if (aq.pitchGain !== undefined) checkNum(aq.pitchGain, "animal.rig.aquatic.pitchGain", 0.0, 6.0, errors);
      if (aq.bankGain !== undefined) checkNum(aq.bankGain, "animal.rig.aquatic.bankGain", 0.0, 2.0, errors);
      if (aq.wingStrokeFreq !== undefined) checkNum(aq.wingStrokeFreq, "animal.rig.aquatic.wingStrokeFreq", 0.5, 24.0, errors);
      if (aq.wingStrokeAmp !== undefined) checkNum(aq.wingStrokeAmp, "animal.rig.aquatic.wingStrokeAmp", 0.0, 1.0, errors);
      if (aq.undulateFreq !== undefined) checkNum(aq.undulateFreq, "animal.rig.aquatic.undulateFreq", 0.5, 24.0, errors);
      if (aq.undulateAmp !== undefined) checkNum(aq.undulateAmp, "animal.rig.aquatic.undulateAmp", 0.0, 0.4, errors);
      if (aq.preferWater !== undefined) checkNum(aq.preferWater, "animal.rig.aquatic.preferWater", 0.0, 1.0, errors);
    }
    if (isPlainObject(raw.rig.swim)) {
      if (raw.rig.swim.depthRange !== undefined) {
        checkVec(raw.rig.swim.depthRange, 2, "animal.rig.swim.depthRange", errors, 0.05, 0.95);
      }
      if (raw.rig.swim.verticalSpeed !== undefined) {
        checkNum(raw.rig.swim.verticalSpeed, "animal.rig.swim.verticalSpeed", 0.01, 2.0, errors);
      }
      if (raw.rig.swim.pitchGain !== undefined) {
        checkNum(raw.rig.swim.pitchGain, "animal.rig.swim.pitchGain", 0.0, 6.0, errors);
      }
      if (raw.rig.swim.bankGain !== undefined) {
        checkNum(raw.rig.swim.bankGain, "animal.rig.swim.bankGain", 0.0, 2.0, errors);
      }
    }
    if (isPlainObject(raw.rig.hover)) {
      if (raw.rig.hover.flightAltitudeRange !== undefined) {
        checkVec(raw.rig.hover.flightAltitudeRange, 2, "animal.rig.hover.flightAltitudeRange", errors, 0.0, 0.9);
      }
      if (raw.rig.hover.verticalSpeed !== undefined) {
        checkNum(raw.rig.hover.verticalSpeed, "animal.rig.hover.verticalSpeed", 0.01, 2.0, errors);
      }
      if (raw.rig.hover.glideThreshold !== undefined) {
        checkNum(raw.rig.hover.glideThreshold, "animal.rig.hover.glideThreshold", 0.0, 1.0, errors);
      }
      if (raw.rig.hover.pitchGain !== undefined) {
        checkNum(raw.rig.hover.pitchGain, "animal.rig.hover.pitchGain", 0.0, 4.0, errors);
      }
      if (raw.rig.hover.bankGain !== undefined) {
        checkNum(raw.rig.hover.bankGain, "animal.rig.hover.bankGain", 0.0, 2.0, errors);
      }
      if (raw.rig.hover.canPerch !== undefined && typeof raw.rig.hover.canPerch !== "boolean") {
        errors.push("animal.rig.hover.canPerch: expected boolean");
      }
      if (raw.rig.hover.foldedWingTip !== undefined) {
        checkVec(raw.rig.hover.foldedWingTip, 3, "animal.rig.hover.foldedWingTip", errors, -2.0, 2.0);
      }
      if (raw.rig.hover.glideBoost !== undefined) {
        checkNum(raw.rig.hover.glideBoost, "animal.rig.hover.glideBoost", 0.5, 3.0, errors);
      }
    }
  }
  if (isPlainObject(raw.behavior)) {
    const b = raw.behavior;
    if (b.paceVariation !== undefined) checkNum(b.paceVariation, "animal.behavior.paceVariation", 0.0, 0.8, errors);
    if (b.burstChance !== undefined) checkNum(b.burstChance, "animal.behavior.burstChance", 0.0, 0.9, errors);
    if (b.canPerch !== undefined && typeof b.canPerch !== "boolean") {
      errors.push("animal.behavior.canPerch: expected boolean");
    }
    if (b.perchChance !== undefined) checkNum(b.perchChance, "animal.behavior.perchChance", 0.0, 1.0, errors);
    if (b.maxPerchLift !== undefined) checkNum(b.maxPerchLift, "animal.behavior.maxPerchLift", 0.0, 0.8, errors);
  }

  if (!isPlainObject(raw.geometry) || !Array.isArray(raw.geometry.parts)) {
    errors.push("animal.geometry.parts: required array");
  } else {
    if (raw.geometry.parts.length === 0 || raw.geometry.parts.length > 64) {
      errors.push("animal.geometry.parts: must have 1..64 items");
    }
    for (let i = 0; i < raw.geometry.parts.length; i++) {
      const p = raw.geometry.parts[i];
      if (!isPlainObject(p)) {
        errors.push(`animal.geometry.parts[${i}]: expected object`);
        continue;
      }
      if (p.space !== "body" && p.space !== "head" && p.space !== "ear") {
        errors.push(`animal.geometry.parts[${i}].space: invalid`);
      }
      if (
        p.shape !== "round_cone" &&
        p.shape !== "capsule" &&
        p.shape !== "ellipsoid" &&
        p.shape !== "sphere"
      ) {
        errors.push(`animal.geometry.parts[${i}].shape: invalid`);
      }
      if (p.op !== "smin" && p.op !== "union") {
        errors.push(`animal.geometry.parts[${i}].op: invalid`);
      }
    }
  }

  const slotNames = new Set<string>();
  if (!isPlainObject(raw.materials) || !Array.isArray(raw.materials.slots)) {
    errors.push("animal.materials.slots: required array");
  } else {
    if (raw.materials.slots.length < 2 || raw.materials.slots.length > 16) {
      errors.push("animal.materials.slots: must have 2..16 slots");
    }
    for (let i = 0; i < raw.materials.slots.length; i++) {
      const s = raw.materials.slots[i];
      if (!isPlainObject(s) || typeof s.name !== "string" || !SLOT_RE.test(s.name)) {
        errors.push(`animal.materials.slots[${i}].name: invalid slot name`);
      } else {
        slotNames.add(s.name);
      }
    }
    if (!slotNames.has("primary")) errors.push('animal.materials.slots: must include "primary"');
    if (Array.isArray(raw.materials.markings)) {
      if (raw.materials.markings.length > 64) {
        errors.push("animal.materials.markings: max 64 rules");
      }
      for (let i = 0; i < raw.materials.markings.length; i++) {
        const m = raw.materials.markings[i];
        if (!isPlainObject(m) || typeof m.material !== "string" || !slotNames.has(m.material)) {
          errors.push(`animal.materials.markings[${i}].material: references unknown slot`);
        } else if (m.kind === "tail_segment") {
          if (m.minT !== undefined) checkNum(m.minT, `animal.materials.markings[${i}].minT`, 0.0, 1.0, errors);
          if (m.maxT !== undefined) checkNum(m.maxT, `animal.materials.markings[${i}].maxT`, 0.0, 1.0, errors);
          if (m.surfaceMargin !== undefined) {
            checkNum(m.surfaceMargin, `animal.materials.markings[${i}].surfaceMargin`, 0.005, 0.2, errors);
          }
        }
      }
    }
  }

  if (!isPlainObject(raw.variants) || Object.keys(raw.variants).length === 0) {
    errors.push("animal.variants: required non-empty map");
  } else {
    if (typeof raw.defaultVariant === "string" && !Object.prototype.hasOwnProperty.call(raw.variants, raw.defaultVariant)) {
      errors.push(`animal.defaultVariant: "${raw.defaultVariant}" not present in variants`);
    }
    for (const [vid, vObj] of Object.entries(raw.variants)) {
      if (!ID_RE.test(vid)) {
        errors.push(`animal.variants.${vid}: invalid variant ID`);
      }
      if (!isPlainObject(vObj) || !isPlainObject(vObj.palettes) || !isPlainObject(vObj.palettes.day)) {
        errors.push(`animal.variants.${vid}.palettes.day: required object`);
        continue;
      }
      const dayPal = vObj.palettes.day;
      if (!Object.prototype.hasOwnProperty.call(dayPal, "primary")) {
        errors.push(`animal.variants.${vid}.palettes.day.primary: required`);
      }
      for (const [tName, tPal] of Object.entries(vObj.palettes)) {
        if (!isPlainObject(tPal)) {
          errors.push(`animal.variants.${vid}.palettes.${tName}: must be object`);
          continue;
        }
        for (const [k, rgbVal] of Object.entries(tPal)) {
          checkRgb(rgbVal, `animal.variants.${vid}.palettes.${tName}.${k}`, errors);
        }
      }
      if (vObj.sizeScale !== undefined) {
        checkNum(vObj.sizeScale, `animal.variants.${vid}.sizeScale`, 0.3, 2.5, errors);
      }
      if (vObj.extraParts !== undefined && (!Array.isArray(vObj.extraParts) || vObj.extraParts.length > 24)) {
        errors.push(`animal.variants.${vid}.extraParts: max 24 parts`);
      }
      if (vObj.partOverrides !== undefined && !isPlainObject(vObj.partOverrides)) {
        errors.push(`animal.variants.${vid}.partOverrides: expected object`);
      }
      if (vObj.faceOverrides !== undefined && !isPlainObject(vObj.faceOverrides)) {
        errors.push(`animal.variants.${vid}.faceOverrides: expected object`);
      }
      if (vObj.tailOverride !== undefined && !isPlainObject(vObj.tailOverride)) {
        errors.push(`animal.variants.${vid}.tailOverride: expected object`);
      }
    }
  }

  return errors.length === 0
    ? { ok: true, errors: [], value: raw as unknown as AnimalSpecV1 }
    : { ok: false, errors };
}

export function assertAnimalSpec(raw: unknown): AnimalSpecV1 {
  const res = validateAnimalSpec(raw);
  if (!res.ok || !res.value) {
    throw new Error(`Invalid AnimalSpecV1:\n- ${res.errors.join("\n- ")}`);
  }
  return res.value;
}

export function validateBackgroundSpec(raw: unknown): ValidationResult<BackgroundSpecV1> {
  const errors: string[] = [];
  scanSafety(raw, "background", errors);
  if (!isPlainObject(raw)) {
    return { ok: false, errors: ["background: root must be a JSON object"] };
  }

  if (raw.schemaVersion !== 1) errors.push("background.schemaVersion: must be 1");
  if (typeof raw.id !== "string" || !ID_RE.test(raw.id)) {
    errors.push("background.id: must match ^[a-z0-9][a-z0-9_-]{0,31}$");
  }
  if (!isPlainObject(raw.label) || typeof raw.label.en !== "string" || !raw.label.en.trim()) {
    errors.push("background.label.en: required non-empty string");
  }
  if (!isPlainObject(raw.space)) {
    errors.push("background.space: required object");
  } else {
    if (raw.space.kind !== "perspective_ground" && raw.space.kind !== "open_volume") {
      errors.push("background.space.kind: must be perspective_ground | open_volume");
    }
    checkNum(raw.space.horizonY, "background.space.horizonY", 0.05, 0.85, errors);
    checkNum(raw.space.floorBottomY, "background.space.floorBottomY", 0.4, 0.99, errors);
    checkNum(raw.space.perspPow, "background.space.perspPow", 0.4, 3.0, errors);
    if (
      typeof raw.space.horizonY === "number" &&
      typeof raw.space.floorBottomY === "number" &&
      raw.space.floorBottomY <= raw.space.horizonY + 0.04
    ) {
      errors.push("background.space: floorBottomY must exceed horizonY + 0.04");
    }
    if (raw.space.water !== undefined) {
      if (!isPlainObject(raw.space.water)) {
        errors.push("background.space.water: expected object");
      } else {
        const w = raw.space.water;
        if (w.mode !== "all" && w.mode !== "front") {
          errors.push("background.space.water.mode: must be all | front");
        }
        checkNum(w.surfaceY, "background.space.water.surfaceY", 0.05, 0.95, errors);
        if (w.shoreZ !== undefined) checkNum(w.shoreZ, "background.space.water.shoreZ", 0.1, 0.9, errors);
        if (w.shoreWaveAmp !== undefined) checkNum(w.shoreWaveAmp, "background.space.water.shoreWaveAmp", 0.0, 0.25, errors);
        if (w.depthRange !== undefined) checkVec(w.depthRange, 2, "background.space.water.depthRange", errors, 0.05, 0.98);
      }
    }
    if (raw.space.perches !== undefined) {
      if (!Array.isArray(raw.space.perches) || raw.space.perches.length > 16) {
        errors.push("background.space.perches: expected array of at most 16 items");
      } else {
        for (let i = 0; i < raw.space.perches.length; i++) {
          const p = raw.space.perches[i];
          if (!isPlainObject(p)) {
            errors.push(`background.space.perches[${i}]: expected object`);
            continue;
          }
          if (typeof p.id !== "string" || !ID_RE.test(p.id)) {
            errors.push(`background.space.perches[${i}].id: invalid id`);
          }
          checkNum(p.x, `background.space.perches[${i}].x`, 0.04, 0.96, errors);
          checkNum(p.z, `background.space.perches[${i}].z`, 0.06, 0.94, errors);
          checkNum(p.y, `background.space.perches[${i}].y`, 0.06, 0.94, errors);
          if (p.width !== undefined) checkNum(p.width, `background.space.perches[${i}].width`, 0.02, 0.5, errors);
          if (p.kinds !== undefined) {
            if (!Array.isArray(p.kinds)) {
              errors.push(`background.space.perches[${i}].kinds: expected array`);
            } else {
              for (const k of p.kinds) {
                if (k !== "bird" && k !== "jump" && k !== "any") {
                  errors.push(`background.space.perches[${i}].kinds: invalid kind "${String(k)}"`);
                }
              }
            }
          }
        }
      }
    }
  }

  if (!isPlainObject(raw.themes) || !isPlainObject(raw.themes.day)) {
    errors.push("background.themes.day: required object");
  } else {
    for (const [tKey, tVal] of Object.entries(raw.themes)) {
      if (!isPlainObject(tVal)) {
        errors.push(`background.themes.${tKey}: expected object`);
        continue;
      }
      if (typeof tVal.isDark !== "boolean") {
        errors.push(`background.themes.${tKey}.isDark: expected boolean`);
      }
      if (typeof tVal.background !== "string" || !HEX_COLOR_RE.test(tVal.background)) {
        errors.push(`background.themes.${tKey}.background: expected #rrggbb`);
      }
      checkRgb(tVal.monoInk, `background.themes.${tKey}.monoInk`, errors);
    }
  }

  if (!Array.isArray(raw.layers)) {
    errors.push("background.layers: required array");
  } else if (raw.layers.length > 32) {
    errors.push("background.layers: max 32 layers");
  } else {
    for (let i = 0; i < raw.layers.length; i++) {
      const layer = raw.layers[i];
      if (!isPlainObject(layer) || typeof layer.type !== "string") {
        errors.push(`background.layers[${i}]: expected object with type`);
        continue;
      }
      if (layer.type === "ascii_props" && Array.isArray(layer.items)) {
        for (let k = 0; k < layer.items.length; k++) {
          const item = layer.items[k];
          if (isPlainObject(item) && Array.isArray(item.lines)) {
            if (item.lines.length > 24) {
              errors.push(`background.layers[${i}].items[${k}].lines: max 24 lines`);
            }
            for (const line of item.lines) {
              if (typeof line !== "string" || line.length > 48) {
                errors.push(`background.layers[${i}].items[${k}].lines: line max 48 chars`);
                break;
              }
            }
          }
        }
      }
    }
  }

  return errors.length === 0
    ? { ok: true, errors: [], value: raw as unknown as BackgroundSpecV1 }
    : { ok: false, errors };
}

export function assertBackgroundSpec(raw: unknown): BackgroundSpecV1 {
  const res = validateBackgroundSpec(raw);
  if (!res.ok || !res.value) {
    throw new Error(`Invalid BackgroundSpecV1:\n- ${res.errors.join("\n- ")}`);
  }
  return res.value;
}

export function validateZooPack(raw: unknown): ValidationResult<ZooPackV1> {
  const errors: string[] = [];
  scanSafety(raw, "zooPack", errors);
  if (!isPlainObject(raw)) {
    return { ok: false, errors: ["zooPack: root must be object"] };
  }
  if (raw.schemaVersion !== 1) errors.push("zooPack.schemaVersion: must be 1");
  if (!Array.isArray(raw.animals)) errors.push("zooPack.animals: required array");
  if (!Array.isArray(raw.backgrounds)) errors.push("zooPack.backgrounds: required array");

  if (Array.isArray(raw.animals)) {
    for (let i = 0; i < raw.animals.length; i++) {
      const r = validateAnimalSpec(raw.animals[i]);
      if (!r.ok) errors.push(...r.errors.map((e) => `animals[${i}].${e}`));
    }
  }
  if (Array.isArray(raw.backgrounds)) {
    for (let i = 0; i < raw.backgrounds.length; i++) {
      const r = validateBackgroundSpec(raw.backgrounds[i]);
      if (!r.ok) errors.push(...r.errors.map((e) => `backgrounds[${i}].${e}`));
    }
  }
  return errors.length === 0
    ? { ok: true, errors: [], value: raw as unknown as ZooPackV1 }
    : { ok: false, errors };
}
