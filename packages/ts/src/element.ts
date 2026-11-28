import { getBackgroundDefinition, listBackgrounds } from "./core/background";
import { getCharacterSpecies, listCharacterSpecies } from "./core/character";
import { SceneEngine } from "./core/engine";
import { registerZooPack } from "./data/pack";
import { resolveTimeInput, TOKYO_LOCATION } from "./env/astronomy";
import type {
  BackgroundStyle,
  CharacterRenderStyle,
  SceneController,
  SceneTheme,
} from "./types";
import type { WeatherOption } from "./env/weather";

const OBSERVED_ATTRS = [
  "species",
  "animal",
  "variant",
  "background",
  "character-style",
  "theme",
  "time",
  "date",
  "weather",
  "bg-style",
  "shiba-style",
  "coat",
  "behavior",
  "cell-height",
  "width",
  "height",
  "dpr",
  "still",
  "pointer",
  "pause-when-hidden",
  "respect-reduced-motion",
  "seed",
] as const;

function parseBool(val: string | null, fallback: boolean): boolean {
  if (val === null) return fallback;
  if (val === "" || val === "true" || val === "1") return true;
  if (val === "false" || val === "0") return false;
  return fallback;
}

function parseOptionalNumber(val: string | null): number | undefined {
  if (val === null || val.trim() === "") return undefined;
  const n = Number(val);
  return Number.isFinite(n) ? n : undefined;
}

let zooSynced = false;
function syncGlobalZooIfPresent(): void {
  if (zooSynced || typeof globalThis === "undefined") return;
  const g = globalThis as { AsciiZoo?: { zooPack?: unknown } };
  if (g.AsciiZoo?.zooPack && listCharacterSpecies().length === 0) {
    try {
      registerZooPack(g.AsciiZoo.zooPack);
      zooSynced = true;
    } catch {
      // Ignore invalid global pack
    }
  }
}

export function defineAsciiSceneElement(tagName = "ascii-scene", defaultSpecies = "shiba"): void {
  if (typeof window === "undefined" || typeof customElements === "undefined") return;
  if (customElements.get(tagName)) return;

  class AsciiSceneElement extends HTMLElement {
    static readonly observedAttributes = OBSERVED_ATTRS;

    private engine: SceneEngine | null = null;

    get controller(): SceneController | null {
      return this.engine;
    }

    connectedCallback(): void {
      if (this.engine) return;
      syncGlobalZooIfPresent();
      if (!this.style.display) this.style.display = "block";
      if (!this.style.position) this.style.position = "relative";

      const fallbackSpecies = listCharacterSpecies()[0]?.id ?? defaultSpecies;
      const rawSpecies = this.getAttribute("species") ?? this.getAttribute("animal") ?? defaultSpecies;
      const species = getCharacterSpecies(rawSpecies) ? rawSpecies : fallbackSpecies;
      const speciesDef = getCharacterSpecies(species);

      const rawVariant = this.getAttribute("variant") ?? this.getAttribute("coat");
      const variant =
        rawVariant && speciesDef && speciesDef.variants.includes(rawVariant)
          ? rawVariant
          : (speciesDef?.defaultVariant ?? rawVariant ?? "aka");

      const fallbackBg = listBackgrounds()[0]?.id ?? "outdoor";
      const rawBg = this.getAttribute("background") ?? "outdoor";
      const background = getBackgroundDefinition(rawBg) ? rawBg : fallbackBg;

      const canvas = document.createElement("canvas");
      canvas.style.display = "block";
      canvas.style.width = "100%";
      canvas.style.height = "100%";
      canvas.setAttribute(
        "aria-label",
        this.getAttribute("aria-label") ?? `Animated ASCII ${speciesDef?.label ?? "Scene"}`,
      );
      this.replaceChildren(canvas);

      const lat = parseOptionalNumber(this.getAttribute("lat"));
      const lon = parseOptionalNumber(this.getAttribute("lon"));
      const tzOffsetMin = parseOptionalNumber(this.getAttribute("tz-offset"));
      const location =
        lat !== undefined && lon !== undefined
          ? { lat, lon, tzOffsetMin, label: this.getAttribute("location-label") ?? undefined }
          : TOKYO_LOCATION;

      const dateAttr = this.getAttribute("date");
      const timeAttr = this.getAttribute("time");
      let resolvedTime: Date | undefined;
      if (dateAttr || timeAttr) {
        let base = new Date();
        if (dateAttr) base = resolveTimeInput(dateAttr, location, base);
        if (timeAttr) base = resolveTimeInput(timeAttr, location, base);
        resolvedTime = base;
      }

      const cellHeightAttr = this.getAttribute("cell-height");
      const cellHeight: number | "auto" =
        cellHeightAttr === null || cellHeightAttr === "auto"
          ? "auto"
          : (parseOptionalNumber(cellHeightAttr) ?? "auto");

      const behaviorAttr = this.getAttribute("behavior") ?? undefined;
      const styleAttr = (this.getAttribute("character-style") ??
        this.getAttribute("shiba-style")) as CharacterRenderStyle | null;

      this.engine = new SceneEngine(
        canvas,
        [
          {
            species,
            variant,
            size: 1.0,
            x: 0.46,
            lane: 0.58,
            facing: 1,
            ...(behaviorAttr ? { behavior: behaviorAttr } : {}),
          },
        ],
        {
          species,
          variant,
          background,
          theme: (this.getAttribute("theme") as SceneTheme | null) ?? "auto",
          time: resolvedTime,
          location,
          weather: (this.getAttribute("weather") as WeatherOption | null) ?? "auto",
          bgStyle: (this.getAttribute("bg-style") as BackgroundStyle | null) ?? "scenic",
          characterStyle: styleAttr ?? "full",
          cellHeight,
          width: parseOptionalNumber(this.getAttribute("width")),
          height: parseOptionalNumber(this.getAttribute("height")),
          dpr: parseOptionalNumber(this.getAttribute("dpr")),
          still: parseBool(this.getAttribute("still"), false),
          pointer: parseBool(this.getAttribute("pointer"), true),
          pauseWhenHidden: parseBool(this.getAttribute("pause-when-hidden"), true),
          respectReducedMotion: parseBool(this.getAttribute("respect-reduced-motion"), true),
          seed: parseOptionalNumber(this.getAttribute("seed")),
          contain: true,
        },
      );
    }

    disconnectedCallback(): void {
      this.engine?.destroy();
      this.engine = null;
    }

    attributeChangedCallback(name: string, oldVal: string | null, newVal: string | null): void {
      if (oldVal === newVal || !this.engine) return;
      switch (name) {
        case "species":
        case "animal":
          if (newVal && getCharacterSpecies(newVal)) {
            const v = this.getAttribute("variant") ?? this.getAttribute("coat") ?? undefined;
            this.engine.setSpecies(newVal, v);
          }
          break;
        case "background":
          if (newVal && getBackgroundDefinition(newVal)) this.engine.setBackground(newVal);
          break;
        case "variant":
        case "coat":
          if (newVal) this.engine.setVariant(newVal);
          break;
        case "theme":
          this.engine.setTheme((newVal as SceneTheme | null) ?? "auto");
          break;
        case "date":
        case "time":
          if (newVal) this.engine.setTime(newVal);
          else if (!this.getAttribute("date") && !this.getAttribute("time")) {
            this.engine.setTime(null);
          }
          break;
        case "weather":
          this.engine.setWeather((newVal as WeatherOption | null) ?? "auto");
          break;
        case "bg-style":
          this.engine.setBgStyle((newVal as BackgroundStyle | null) ?? "scenic");
          break;
        case "character-style":
        case "shiba-style":
          this.engine.setCharacterStyle((newVal as CharacterRenderStyle | null) ?? "full");
          break;
        case "behavior":
          if (newVal) this.engine.setBehaviorAll(newVal);
          break;
        case "cell-height":
          this.engine.setCellHeight(
            !newVal || newVal === "auto" ? "auto" : (parseOptionalNumber(newVal) ?? "auto"),
          );
          break;
        case "width":
        case "height":
          this.engine.setSize(
            parseOptionalNumber(this.getAttribute("width")),
            parseOptionalNumber(this.getAttribute("height")),
          );
          break;
      }
    }
  }

  customElements.define(tagName, AsciiSceneElement);
}

export function defineAsciiShibaElement(tagName = "ascii-shiba"): void {
  defineAsciiSceneElement(tagName, "shiba");
}

defineAsciiShibaElement();
defineAsciiSceneElement("ascii-scene", "shiba");
