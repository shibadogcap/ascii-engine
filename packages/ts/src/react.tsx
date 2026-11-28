import { useEffect, useRef } from "react";
import { mountScene } from "./core/engine";
import { registerZooPack } from "./data/pack";
import type { CharacterCastItem, SceneEngineOptions, ZooPackV1 } from "./index";

export interface AsciiSceneProps extends SceneEngineOptions {
  pack?: ZooPackV1;
  cast?: CharacterCastItem[];
  className?: string;
  style?: React.CSSProperties;
  ariaLabel?: string;
}

export type AsciiShibaProps = AsciiSceneProps;

export function AsciiScene({
  pack,
  cast,
  species = "shiba",
  variant,
  coat,
  background = "outdoor",
  backgroundOptions,
  theme = "auto",
  time,
  location,
  weather = "auto",
  characterStyle,
  shibaStyle,
  stage = "full",
  bgStyle,
  pointer = true,
  still = false,
  contain = true,
  environment = true,
  cellHeight = "auto",
  width,
  height,
  dpr,
  maxFps,
  pauseWhenHidden = true,
  respectReducedMotion = true,
  contrast = 1.9,
  fontFamily,
  seed,
  className,
  style,
  ariaLabel = "Animated ASCII Scene",
}: AsciiSceneProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    if (pack) registerZooPack(pack);
    const ctrl = mountScene(canvas, {
      cast,
      species,
      variant,
      coat,
      background,
      backgroundOptions,
      theme,
      time,
      location,
      weather,
      characterStyle,
      shibaStyle,
      stage,
      bgStyle,
      pointer,
      still,
      contain,
      environment,
      cellHeight,
      width,
      height,
      dpr,
      maxFps,
      pauseWhenHidden,
      respectReducedMotion,
      contrast,
      fontFamily,
      seed,
    });
    return () => ctrl.destroy();
  }, [
    pack,
    cast,
    species,
    variant,
    coat,
    background,
    backgroundOptions,
    theme,
    time,
    location,
    weather,
    characterStyle,
    shibaStyle,
    stage,
    bgStyle,
    pointer,
    still,
    contain,
    environment,
    cellHeight,
    width,
    height,
    dpr,
    maxFps,
    pauseWhenHidden,
    respectReducedMotion,
    contrast,
    fontFamily,
    seed,
  ]);

  return (
    <canvas
      ref={canvasRef}
      className={className}
      style={{ display: "block", width: "100%", height: "100%", ...style }}
      aria-label={ariaLabel}
    />
  );
}

export function AsciiShiba(props: AsciiShibaProps) {
  return (
    <AsciiScene
      ariaLabel="Animated ASCII Shiba Inu"
      {...props}
      species={props.species ?? "shiba"}
      background={props.background ?? "outdoor"}
    />
  );
}
