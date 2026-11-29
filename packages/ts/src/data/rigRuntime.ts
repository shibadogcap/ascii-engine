import type {
  ActorBounds,
  ActorSocialState,
  CharacterActor,
  CharacterCastItem,
  CharacterRenderContext,
  CharacterUpdateContext,
  CharacterWorldEvent,
} from "../core/character";
import type { CellWriter, ViewportMetrics } from "../core/grid";
import { angleDiff, clamp, lerp, type Vec3 } from "../core/math";
import { BallProp } from "../core/props";
import {
  createQuadrupedFeet,
  DEFAULT_QUADRUPED_GAIT,
  type FootAnchor,
  type FrontLegPose,
  type QuadrupedGaitParams,
  solve2BoneXY,
  solveQuadrupedHindLeg,
  stepBicycleArc,
  updateQuadrupedFeet,
} from "../core/quadruped";
import type { DayPhase, FloatingParticle, SceneSpace, StagePerch } from "../core/scene";
import { renderSdfActorToGrid, renderWireframeSkeleton } from "../core/sdf";
import {
  type BipedLegPose,
  buildDataAnimalSkeleton,
  type DataAnimalPose,
  DataAnimalSdfVolume,
  type WingPose,
} from "./sdfRuntime";
import type { AnimalSpecV1, TailSpec, VariantSpec } from "./types";

const KNOWN_BEHAVIORS = new Set(["trot", "zoomies", "sit", "nap", "sniff", "hop", "stretch", "kyohi"]);

export class DataCharacterActor implements CharacterActor {
  readonly id: number;
  readonly spec: AnimalSpecV1;
  readonly species: string;
  private _variant: string;
  size: number;
  collar: boolean;

  x: number;
  z: number;
  worldX = 0;
  worldZ = 0;

  heading: number;
  speed = 0;
  turnRate = 0;
  spineBend = 0;

  behavior: string;
  ballPhase: "idle" | "alert" | "chasing" | "pickup" | "returning" | "presenting" | "stalk" | "pounce" | "admire" = "idle";
  ballTimer = 0;
  dipBlend = 0;

  dayPhase: DayPhase = "day";
  isVisitor = false;
  social: ActorSocialState = {
    playMode: "none",
    playPartner: null,
    playSign: 1,
    playAnchorX: 0.5,
    playAnchorZ: 0.56,
    exitX: 1.18,
    visitorEntered: false,
  };

  targetX: number;
  targetZ: number;
  cruiseSpeed: number;
  jumpOffset = 0;
  jumpVel = 0;

  time: number;
  behaviorTimer: number;
  blinkTimer: number;
  blinkDuration = 0;
  earTwitchTimer: number;
  petTimer = 0;
  particleTimer = 0;

  gaitPhase = 0;
  private readonly feet: [FootAnchor, FootAnchor, FootAnchor, FootAnchor] | null;
  private readonly gaitParams: QuadrupedGaitParams | null;
  private readonly pawY: number;

  hopCycle = 0;
  hopActive = false;
  private hopIsBoundStyle = false;
  bodyPitch = 0;
  bankRoll = 0;
  swimYNorm = 0.48;
  targetSwimY = 0.48;
  swimVy = 0;
  airLiftNorm = 0;
  targetAirLift = 0.28;
  airVy = 0;
  wingFoldBlend = 0;
  glideBlend = 0;
  swimBlend = 0;

  activePerchId: string | null = null;
  perchPhase: "none" | "approach" | "jumping_up" | "perched" | "jumping_down" = "none";
  perchLiftNorm = 0;
  supportLiftNorm = 0;
  private perchJumpT = 0;
  private perchStartX = 0;
  private perchStartZ = 0;
  private perchStartLift = 0;
  private perchTargetX = 0;
  private perchTargetZ = 0;
  private perchTargetLift = 0;
  private pendingRestBehavior: string | null = null;

  private prevInWater = false;
  private waterDepthCheckInit = false;
  private paceMult = 1.0;
  private paceTimer = 2.0;
  private lastSpace: SceneSpace | null = null;
  private lastPeers: ReadonlyArray<CharacterActor> = [];
  private lastCssH = 0;

  sitBlend = 0;
  napBlend = 0;
  sniffBlend = 0;
  stretchBlend = 0;
  stalkBlend = 0;
  runBlend = 0;
  lookPitch = 0;
  lookYaw = 0;
  smoothTongue = 0;
  wagBoost = 0;
  private undulatePhaseAcc = 0;
  private tailWagPhase = 0;
  private tailSwayPhase = 0;

  private lastScalePx = 0;
  private readonly rng: () => number;

  constructor(
    spec: AnimalSpecV1,
    id: number,
    item: CharacterCastItem,
    rng: () => number,
  ) {
    this.spec = spec;
    this.species = spec.id;
    this.id = id;
    this.rng = rng;

    const rawVar = item.variant ?? item.coat ?? spec.defaultVariant;
    this._variant = spec.variants[rawVar] ? rawVar : spec.defaultVariant;
    this.size = item.size ?? spec.defaultSize ?? 1.0;
    this.collar = item.collar ?? spec.accessories?.collar?.enabledByDefault ?? false;
    this.x = item.x ?? 0.46;
    this.z = item.lane ?? 0.58;
    this.behavior = this.normalizeBehavior(item.behavior);

    const facing = item.facing ?? 1;
    this.heading = facing === 1 ? 0.22 : Math.PI - 0.22;
    const isBoundSpec =
      spec.locomotion === "quadruped" && spec.rig.quadruped?.gait?.mode === "bound";
    const isSprintInit =
      this.behavior === "zoomies" ||
      (isBoundSpec && (this.behavior === "hop" || this.behavior === "trot"));
    const goRightInit =
      this.x >= 0.35 && this.x <= 0.65 ? Math.cos(this.heading) >= 0 : this.x < 0.5;
    this.targetX = isSprintInit
      ? goRightInit
        ? 0.84
        : 0.16
      : clamp(this.x + Math.cos(this.heading) * 0.28, 0.16, 0.84);
    this.targetZ = clamp(this.z + Math.sin(this.heading) * 0.24, 0.18, 0.84);

    const [cMin, cMax] = spec.behavior?.cruiseSpeed ?? [0.55, 0.83];
    this.cruiseSpeed = cMin + rng() * Math.max(0.05, cMax - cMin);

    this.time = rng() * 10;
    this.undulatePhaseAcc = this.time * 2.2;
    this.tailWagPhase = this.time * 3.0;
    this.tailSwayPhase = this.time * 2.0;
    this.behaviorTimer = 5.5 + rng() * 5.5;
    this.paceTimer = 1.6 + rng() * 2.4;
    this.paceMult = this.samplePaceMult();
    this.blinkTimer = 2.4 + rng() * 4.0;
    this.earTwitchTimer = 3.5 + rng() * 5.5;

    this.pawY = spec.rig.pawY ?? 0.035;
    if (spec.locomotion === "quadruped" && spec.rig.quadruped) {
      const q = spec.rig.quadruped;
      this.feet = createQuadrupedFeet(this.heading, this.worldX, this.worldZ, q.sockets, this.pawY);
      this.gaitParams = {
        ...DEFAULT_QUADRUPED_GAIT,
        pawY: this.pawY,
        ...(q.gait ?? {}),
      };
    } else {
      this.feet = null;
      this.gaitParams = null;
    }

    if (spec.locomotion === "swim") {
      const [dy0, dy1] = spec.rig.swim?.depthRange ?? [0.22, 0.82];
      this.swimYNorm = clamp(dy0 + rng() * Math.max(0.05, dy1 - dy0), dy0, dy1);
      this.targetSwimY = clamp(dy0 + rng() * Math.max(0.05, dy1 - dy0), dy0, dy1);
    } else if (spec.rig.aquatic) {
      this.swimYNorm = 0.28 + rng() * 0.44;
      this.targetSwimY = 0.28 + rng() * 0.44;
    } else if (spec.locomotion === "hover") {
      const canPerch = spec.rig.hover?.canPerch !== false;
      const [hy0, hy1] = spec.rig.hover?.flightAltitudeRange ?? [0.16, 0.44];
      const startsFlying =
        !canPerch ||
        this.behavior === "trot" ||
        this.behavior === "zoomies" ||
        this.behavior === "hop";
      this.airLiftNorm = startsFlying ? hy0 + rng() * Math.max(0.04, hy1 - hy0) : 0;
      this.targetAirLift = startsFlying ? this.airLiftNorm : 0;
      this.wingFoldBlend = startsFlying ? 0 : 1;
    }

    this.snapStill();
  }

  private getVariantSpec(): VariantSpec | undefined {
    return this.spec.variants[this._variant] ?? this.spec.variants[this.spec.defaultVariant];
  }

  private getSizeScale(): number {
    return this.getVariantSpec()?.sizeScale ?? 1.0;
  }

  private resolveTailSpec(): TailSpec | undefined {
    const ov = this.getVariantSpec()?.tailOverride;
    return ov ? ({ ...this.spec.geometry.tail, ...ov } as TailSpec) : this.spec.geometry.tail;
  }

  private samplePaceMult(): number {
    const pv = this.spec.behavior?.paceVariation ?? 0.22;
    const burst = this.spec.behavior?.burstChance ?? 0.14;
    if (pv <= 0 && burst <= 0) return 1.0;
    if (this.rng() < burst) return 1.24 + this.rng() * 0.28;
    return clamp(1 + (this.rng() * 2 - 1) * pv, 0.72, 1.48);
  }

  private hasAquaticMode(): boolean {
    return Boolean(this.spec.rig.aquatic);
  }

  private resolveTerrainZBounds(space: SceneSpace): [number, number] {
    const wz = space.waterZone;
    if (!wz || wz.mode === "all") return [0.06, 0.94];
    const shoreZ = space.shoreZAt ? space.shoreZAt(this.x, this.time) : wz.shoreZ;
    if (this.spec.locomotion === "swim") {
      const zMin = Math.min(0.84, Math.max(shoreZ + 0.08, wz.shoreZ + wz.shoreWaveAmp * 1.4 + 0.06));
      return [zMin, 0.94];
    }
    if (this.hasAquaticMode()) {
      return [0.1, 0.92];
    }
    if (this.spec.locomotion === "hover") {
      const wantsFlight =
        this.spec.rig.hover?.canPerch === false ||
        this.behavior === "trot" ||
        this.behavior === "zoomies" ||
        this.behavior === "hop";
      if (wantsFlight || this.airLiftNorm > 0.05) return [0.08, 0.88];
      return [0.08, Math.max(0.14, shoreZ - 0.07)];
    }
    return [0.08, Math.max(0.14, shoreZ - 0.06)];
  }

  private resolveSuspensionParams(isBoundStyle: boolean) {
    const g = this.gaitParams;
    const rawGait = this.spec.rig.quadruped?.gait;
    const cycleSec = g?.boundCycleSec ?? (isBoundStyle ? 0.56 : 0.44);
    const height = g?.boundHeight ?? (isBoundStyle ? 0.62 : 0.26);
    const pitchAmp = g?.boundPitchAmp ?? (isBoundStyle ? 0.34 : 0.2);
    const crouch = g?.boundCrouch ?? (isBoundStyle ? 0.052 : 0.026);
    const leadLag = clamp(g?.boundLeadLag ?? (isBoundStyle ? 0.03 : 0.14), 0, 0.35);
    const flightDuty = clamp(g?.boundFlightDuty ?? (isBoundStyle ? 0.62 : 0.54), 0.25, 0.85);
    const stride = rawGait?.boundStride ?? (isBoundStyle ? 1.18 : 1.06);
    const spineFlex = rawGait?.boundSpineFlex ?? (isBoundStyle ? 0.14 : 0.07);
    const crouchEnd = (1 - flightDuty) * 0.56;
    const flightEnd = crouchEnd + flightDuty;
    return {
      cycleSec,
      height,
      pitchAmp,
      crouch,
      leadLag,
      flightDuty,
      crouchEnd,
      flightEnd,
      stride,
      spineFlex,
    };
  }

  private isBoundMode(): boolean {
    if (this.spec.locomotion !== "quadruped") return false;
    return this.gaitParams?.mode === "bound";
  }

  private shouldUseSuspension(
    desiredSpeed: number,
    headingErr = 0,
  ): { active: boolean; isBoundStyle: boolean } {
    if (this.spec.locomotion !== "quadruped") {
      return { active: false, isBoundStyle: false };
    }
    const moving =
      desiredSpeed > 0.05 ||
      this.ballPhase === "chasing" ||
      this.social.playMode === "chase" ||
      this.social.playMode === "flee";
    if (!moving) return { active: false, isBoundStyle: false };
    const mode = this.gaitParams?.mode ?? "walk";
    if (mode === "bound") {
      return { active: true, isBoundStyle: true };
    }
    const maxErr = this.hopActive || this.behavior === "zoomies" ? 2.15 : 1.75;
    if (headingErr >= maxErr) {
      return { active: false, isBoundStyle: false };
    }
    if (mode === "gallop") {
      return { active: true, isBoundStyle: false };
    }
    const thr = this.gaitParams?.gallopThreshold;
    if (
      thr !== undefined &&
      (desiredSpeed >= thr ||
        (this.hopActive && Math.max(desiredSpeed, this.speed) >= thr * 0.85))
    ) {
      return { active: true, isBoundStyle: false };
    }
    return { active: false, isBoundStyle: false };
  }

  private snapFeetUnderBody(): void {
    if (!this.feet) return;
    const ch = Math.cos(this.heading);
    const sh = Math.sin(this.heading);
    for (let i = 0; i < 4; i++) {
      const f = this.feet[i];
      f.wx = this.worldX + f.sockX * ch - f.sockZ * sh;
      f.wz = this.worldZ + f.sockX * sh + f.sockZ * ch;
      f.wy = this.pawY;
      f.startX = f.wx;
      f.startZ = f.wz;
      f.targetX = f.wx;
      f.targetZ = f.wz;
      f.stepProgress = 1;
    }
  }

  private findAvailablePerch(
    space: SceneSpace | null | undefined,
    kind: "bird" | "jump",
    maxLift = 0.25,
  ): StagePerch | null {
    const perches = space?.perches;
    if (!perches || perches.length === 0) return null;
    const candidates: StagePerch[] = [];
    for (const p of perches) {
      if (!p.kinds.includes(kind) && !p.kinds.includes("any")) continue;
      const elev = space.zToScreenY(p.z, 1) - p.y;
      if (kind === "jump" && (elev < 0.005 || elev > maxLift)) continue;
      if (kind === "bird" && elev < -0.02) continue;
      let occupied = false;
      for (const peer of this.lastPeers) {
        if (peer.id === this.id || peer.social?.playMode === "leave") continue;
        if (peer.activePerchId === p.id || Math.hypot(peer.x - p.x, peer.z - p.z) < 0.09) {
          occupied = true;
          break;
        }
      }
      if (!occupied) candidates.push(p);
    }
    if (candidates.length === 0) return null;
    candidates.sort((a, b) => Math.hypot(a.x - this.x, a.z - this.z) - Math.hypot(b.x - this.x, b.z - this.z));
    const poolSize = candidates.length > 1 && this.rng() < 0.72 ? Math.min(2, candidates.length) : candidates.length;
    return candidates[Math.floor(this.rng() * poolSize)] ?? candidates[0];
  }

  private resolveSwimDepthRange(
    space?: SceneSpace | null,
    scalePx?: number,
    cssH?: number,
  ): [number, number] {
    const [a0, a1] = this.spec.rig.swim?.depthRange ?? [0.22, 0.82];
    const wz = space?.waterZone ?? this.lastSpace?.waterZone;
    if (!wz) return [a0, a1];
    const [w0, w1] = wz.depthRange ?? [Math.max(0.16, wz.surfaceY + 0.04), 0.9];
    const scaleUse = scalePx ?? this.lastScalePx;
    const cssHUse = cssH ?? this.lastCssH;
    const topBodyBL = (this.spec.bounds?.midY ?? 0.44) + 0.46;
    const bobClear = (this.spec.rig.swim?.bobAmp ?? 0.06) * 0.28;
    const topClearanceNorm =
      scaleUse > 0 && cssHUse > 0
        ? clamp(((topBodyBL + bobClear) * scaleUse) / cssHUse, 0.12, 0.46)
        : 0.24;
    if (wz.mode === "front") {
      const localShoreZ = space?.shoreZAt ? space.shoreZAt(this.x, this.time) : wz.shoreZ;
      const worstShoreZ = Math.max(localShoreZ, wz.shoreZ + wz.shoreWaveAmp * 1.4);
      const surfY = space ? Math.max(wz.surfaceY, space.zToScreenY(worstShoreZ, 1)) : wz.surfaceY;
      const safeLo = clamp(surfY + topClearanceNorm + 0.025, 0.3, 0.98);
      const safeHi = clamp(Math.max(safeLo + 0.03, w1), safeLo + 0.02, 0.99);
      return [safeLo, safeHi];
    }
    const lo = Math.max(a0, w0);
    const hi = Math.min(a1, w1);
    const [baseLo, baseHi] = hi - lo >= 0.1 ? [lo, hi] : [w0, w1];
    const surfY = wz.surfaceY;
    const safeLo = clamp(Math.max(baseLo, surfY + topClearanceNorm * 0.85), 0.24, 0.78);
    const safeHi = clamp(Math.max(safeLo + 0.14, baseHi), safeLo + 0.1, 0.94);
    return [safeLo, safeHi];
  }

  private computeBaseScreenY(scalePx: number, cssH: number, space: SceneSpace): number {
    if (this.spec.locomotion === "swim") {
      const sw = this.spec.rig.swim;
      const [dy0, dy1] = this.resolveSwimDepthRange(space, scalePx, cssH);
      const yNorm = clamp(this.swimYNorm, dy0, dy1);
      const bob = Math.sin(this.time * (sw?.bobFreq ?? 1.6)) * (sw?.bobAmp ?? 0.06) * scalePx * 0.25;
      const rawY = yNorm * cssH + bob;
      return space.waterZone?.mode === "front" ? Math.max(dy0 * cssH, rawY) : rawY;
    }
    const groundY = space.zToScreenY(this.z, cssH) - this.supportLiftNorm * cssH;
    if (this.hasAquaticMode() && this.swimBlend > 0.01) {
      if (space.waterZone?.mode === "all") {
        const swimY = this.swimYNorm * cssH + Math.sin(this.time * 1.8) * scalePx * 0.04;
        return lerp(groundY, swimY, this.swimBlend);
      }
      return groundY + Math.sin(this.time * 2.5) * scalePx * 0.032 * this.swimBlend;
    }
    return groundY;
  }

  private computeScreenLiftPx(groundY: number, cssH: number): number {
    if (this.spec.locomotion === "hover") {
      return Math.min(this.airLiftNorm * cssH, Math.max(0, groundY - cssH * 0.14));
    }
    return Math.min(this.perchLiftNorm * cssH, Math.max(0, groundY - cssH * 0.12));
  }

  get variant(): string {
    return this._variant;
  }

  set variant(v: string) {
    this.setVariant(v);
  }

  get ignoreOverlap(): boolean {
    return this.social.playMode === "leave" || (this.isVisitor && !this.social.visitorEntered);
  }

  private normalizeBehavior(b?: string): string {
    const raw = b === "kyohi" ? "stretch" : b;
    const def = this.spec.behavior?.default ?? "trot";
    if (!raw) return def;
    const supported = this.spec.behavior?.supported;
    if (supported && supported.includes(raw)) return raw;
    return KNOWN_BEHAVIORS.has(raw) ? raw : def;
  }

  setVariant(variant: string): void {
    if (this.spec.variants[variant]) this._variant = variant;
  }

  snapStill(): void {
    this.sitBlend = this.behavior === "sit" ? 1 : 0;
    this.napBlend = this.behavior === "nap" ? 1 : 0;
    this.sniffBlend = this.behavior === "sniff" ? 1 : 0;
    this.stretchBlend = this.behavior === "stretch" || this.behavior === "kyohi" ? 1 : 0;
    this.runBlend = this.behavior === "zoomies" ? 1 : 0;
    this.smoothTongue = this.behavior === "zoomies" ? 1 : 0;
    const zoomSpd = this.spec.behavior?.zoomiesSpeed ?? 1.7;
    this.speed =
      this.behavior === "zoomies"
        ? zoomSpd
        : this.behavior === "trot" || (this.behavior === "hop" && this.spec.locomotion === "quadruped")
          ? this.cruiseSpeed
          : 0;
    this.bankRoll = 0;
    this.swimVy = 0;
    this.airVy = 0;
    this.glideBlend = 0;

    const movingPose =
      this.behavior === "trot" || this.behavior === "zoomies" || this.behavior === "hop";
    const mode = this.gaitParams?.mode ?? "walk";
    const thr = this.gaitParams?.gallopThreshold;
    const gallopSnap =
      this.spec.locomotion === "quadruped" &&
      (mode === "gallop" || (thr !== undefined && this.speed >= thr));
    if (movingPose && (this.isBoundMode() || gallopSnap)) {
      this.hopIsBoundStyle = this.isBoundMode();
      const suspP = this.resolveSuspensionParams(this.hopIsBoundStyle);
      this.hopActive = true;
      this.hopCycle = this.hopIsBoundStyle ? 0.38 : 0.45;
      this.jumpOffset = this.hopIsBoundStyle ? suspP.height * 0.85 : suspP.height * 0.78;
      this.bodyPitch = this.hopIsBoundStyle ? suspP.pitchAmp * 0.25 : 0.03;
    } else {
      this.hopActive = false;
      this.hopIsBoundStyle = false;
      this.hopCycle = 0;
      this.jumpOffset = 0;
      this.bodyPitch = 0;
    }

    if (this.spec.locomotion === "hover") {
      const canPerch = this.spec.rig.hover?.canPerch !== false;
      const [hy0, hy1] = this.spec.rig.hover?.flightAltitudeRange ?? [0.16, 0.44];
      if (!canPerch || movingPose) {
        this.airLiftNorm = Math.max(this.airLiftNorm, (hy0 + hy1) * 0.55);
        this.targetAirLift = this.airLiftNorm;
        this.wingFoldBlend = 0;
      } else {
        this.airLiftNorm = 0;
        this.targetAirLift = 0;
        this.wingFoldBlend = 1;
      }
    } else if (this.spec.locomotion === "swim") {
      const [dy0, dy1] = this.resolveSwimDepthRange(this.lastSpace);
      if (this.behavior === "nap") {
        this.swimYNorm = clamp(dy1 - 0.05, dy0, dy1);
      } else {
        this.swimYNorm = clamp(this.swimYNorm, dy0, dy1);
      }
    }

    if (this.feet) {
      const ch = Math.cos(this.heading);
      const sh = Math.sin(this.heading);
      const offsets =
        this.behavior === "trot" || this.behavior === "zoomies"
          ? [0.08, -0.05, -0.06, 0.08]
          : [0.02, -0.02, -0.02, 0.02];
      for (let i = 0; i < 4; i++) {
        const f = this.feet[i];
        const lx = f.sockX + offsets[i];
        f.wx = this.worldX + lx * ch - f.sockZ * sh;
        f.wz = this.worldZ + lx * sh + f.sockZ * ch;
        f.wy = i === 1 && this.behavior === "trot" ? this.pawY + 0.04 : this.pawY;
        f.stepProgress = 1;
      }
    }
  }

  setBehavior(behavior: string, duration?: number): void {
    const prevWasFlight =
      this.spec.locomotion === "hover" &&
      (this.behavior === "trot" || this.behavior === "zoomies" || this.behavior === "hop");
    const next = this.normalizeBehavior(behavior);
    const isRest = next === "sit" || next === "nap" || next === "sniff";
    this.ballPhase = "idle";

    if (this.perchPhase === "approach" && !isRest) {
      this.perchPhase = "none";
      this.activePerchId = null;
      this.pendingRestBehavior = null;
    }
    if (this.perchPhase === "perched" && isRest) {
      this.behavior = next;
      this.behaviorTimer = duration ?? 5.5 + this.rng() * 6;
      return;
    }

    if (
      this.spec.behavior?.canPerch &&
      this.spec.locomotion !== "hover" &&
      this.spec.locomotion !== "swim" &&
      isRest &&
      this.perchPhase === "none" &&
      this.social.playMode === "none" &&
      this.lastSpace &&
      !this.lastSpace.isPointInWater?.(this.x, this.z, this.time) &&
      this.rng() < (this.spec.behavior.perchChance ?? 0.35)
    ) {
      const perch = this.findAvailablePerch(
        this.lastSpace,
        "jump",
        this.spec.behavior.maxPerchLift ?? 0.14,
      );
      if (perch) {
        this.activePerchId = perch.id;
        this.perchPhase = "approach";
        this.perchTargetX = perch.x;
        this.perchTargetZ = perch.z;
        this.perchTargetLift = Math.max(0, this.lastSpace.zToScreenY(perch.z, 1) - perch.y);
        this.pendingRestBehavior = next;
        this.behavior = "trot";
        this.behaviorTimer = duration ?? 5.5 + this.rng() * 6;
        return;
      }
    }

    this.behavior = next;
    this.behaviorTimer = duration ?? 5.5 + this.rng() * 6;

    if (this.spec.locomotion === "hover") {
      if (isRest && !this.activePerchId && this.lastSpace && this.rng() < (this.spec.behavior?.perchChance ?? 0.72)) {
        const perch = this.findAvailablePerch(this.lastSpace, "bird");
        if (perch) {
          this.activePerchId = perch.id;
          this.targetX = perch.x;
          this.targetZ = perch.z;
          this.perchTargetX = perch.x;
          this.perchTargetZ = perch.z;
          this.perchTargetLift = Math.max(0, this.lastSpace.zToScreenY(perch.z, 1) - perch.y);
        }
      } else if (!isRest) {
        if (this.supportLiftNorm > 0) {
          this.airLiftNorm += this.supportLiftNorm;
          this.supportLiftNorm = 0;
        }
        this.activePerchId = null;
        this.perchTargetLift = 0;
      }
    }

    if (next === "trot" || next === "zoomies" || (next === "hop" && this.isBoundMode())) {
      this.pickWanderTarget();
      if (next === "trot" || next === "hop") {
        const [cMin, cMax] = this.spec.behavior?.cruiseSpeed ?? [0.46, 0.85];
        this.cruiseSpeed = cMin + this.rng() * Math.max(0.05, cMax - cMin);
        this.paceMult = this.samplePaceMult();
        this.paceTimer = 1.6 + this.rng() * 2.4;
      }
      if (this.spec.locomotion === "hover" && !prevWasFlight && this.airLiftNorm < 0.06) {
        this.speed = Math.max(this.speed, this.cruiseSpeed * 0.68);
      }
    } else if (next === "hop") {
      this.pickWanderTarget();
      this.jumpVel = 1.18;
      this.wagBoost = 0.85;
    }
  }

  private pickWanderTarget(): void {
    const sp = this.lastSpace;
    const wz = sp?.waterZone;
    const [zMin, zMax] = sp ? this.resolveTerrainZBounds(sp) : [0.1, 0.9];

    if (this.spec.locomotion === "swim") {
      const [dy0, dy1] = this.resolveSwimDepthRange(sp);
      for (let attempt = 0; attempt < 6; attempt++) {
        const candY = dy0 + this.rng() * Math.max(0.05, dy1 - dy0);
        if (Math.abs(candY - this.swimYNorm) >= 0.16 || attempt === 5) {
          this.targetSwimY = candY;
          break;
        }
      }
    } else if (this.hasAquaticMode() && wz?.mode === "all") {
      const [dy0, dy1] = wz.depthRange ?? [0.22, 0.80];
      for (let attempt = 0; attempt < 6; attempt++) {
        const candY = dy0 + this.rng() * Math.max(0.05, dy1 - dy0);
        if (Math.abs(candY - this.swimYNorm) >= 0.15 || attempt === 5) {
          this.targetSwimY = candY;
          break;
        }
      }
    } else if (this.spec.locomotion === "hover") {
      const [hy0, hy1] = this.spec.rig.hover?.flightAltitudeRange ?? [0.16, 0.44];
      for (let attempt = 0; attempt < 6; attempt++) {
        const candH = hy0 + this.rng() * Math.max(0.04, hy1 - hy0);
        if (Math.abs(candH - this.airLiftNorm) >= 0.1 || attempt === 5) {
          this.targetAirLift = candH;
          break;
        }
      }
    }

    const tooCloseToRestingPeer = (cx: number, cz: number): boolean => {
      for (const peer of this.lastPeers) {
        if (peer.id === this.id || peer.social?.playMode === "leave") continue;
        if ((peer.speed ?? 0.5) < 0.05 && Math.hypot(cx - peer.x, cz - peer.z) < 0.13) {
          return true;
        }
      }
      return false;
    };

    if (this.hasAquaticMode() && wz?.mode === "front" && sp) {
      const wantWater = this.rng() < (this.spec.rig.aquatic?.preferWater ?? 0.5);
      for (let attempt = 0; attempt < 8; attempt++) {
        const tx = 0.14 + this.rng() * 0.72;
        const shoreZ = sp.shoreZAt ? sp.shoreZAt(tx, this.time) : wz.shoreZ;
        const tz = wantWater
          ? clamp(shoreZ + 0.08 + this.rng() * Math.max(0.06, 0.88 - shoreZ - 0.08), shoreZ + 0.07, 0.9)
          : clamp(0.12 + this.rng() * Math.max(0.05, shoreZ - 0.19), 0.1, Math.max(0.14, shoreZ - 0.06));
        if (!tooCloseToRestingPeer(tx, tz) || attempt === 7) {
          this.targetX = tx;
          this.targetZ = tz;
          return;
        }
      }
    }

    const zLow = Math.max(0.1, zMin);
    const zHigh = Math.min(0.9, zMax);
    const zSpan = Math.max(0.05, zHigh - zLow);

    if (
      this.behavior === "zoomies" ||
      (this.isBoundMode() && (this.behavior === "hop" || this.behavior === "trot"))
    ) {
      const goRight =
        this.x >= 0.35 && this.x <= 0.65 ? Math.cos(this.heading) >= 0 : this.x <= 0.65;
      for (let attempt = 0; attempt < 4; attempt++) {
        const tx =
          this.x >= 0.35 && this.x <= 0.65
            ? goRight
              ? 0.72 + this.rng() * 0.14
              : 0.14 + this.rng() * 0.14
            : goRight
              ? 0.7 + this.rng() * 0.16
              : 0.14 + this.rng() * 0.16;
        const tz = clamp(zLow + zSpan * (0.28 + this.rng() * 0.44), zLow, zHigh);
        if (!tooCloseToRestingPeer(tx, tz) || attempt === 3) {
          this.targetX = tx;
          this.targetZ = tz;
          return;
        }
      }
    }

    // Regularly pick across front/back depth bands so creatures roam in 3D instead of a flat line.
    if (this.rng() < 0.48) {
      for (let attempt = 0; attempt < 5; attempt++) {
        const zBand =
          this.z > zLow + zSpan * 0.5
            ? zLow + this.rng() * zSpan * 0.42
            : zLow + zSpan * (0.58 + this.rng() * 0.42);
        const tx = 0.14 + this.rng() * 0.72;
        const tz = clamp(zBand, zLow, zHigh);
        if (!tooCloseToRestingPeer(tx, tz) || attempt === 4) {
          this.targetX = tx;
          this.targetZ = tz;
          return;
        }
      }
    }

    const baseH = this.heading;
    for (let attempt = 0; attempt < 8; attempt++) {
      const spread = (this.rng() - 0.5) * Math.PI * 1.25;
      const dist = 0.24 + this.rng() * 0.36;
      const tx = this.x + Math.cos(baseH + spread) * dist;
      const tz = this.z + Math.sin(baseH + spread) * dist;
      if (tx >= 0.12 && tx <= 0.88 && tz >= zLow && tz <= zHigh && !tooCloseToRestingPeer(tx, tz)) {
        this.targetX = tx;
        this.targetZ = tz;
        return;
      }
    }
    this.targetX = 0.16 + this.rng() * 0.68;
    this.targetZ = zLow + this.rng() * zSpan;
  }

  private emitSpark(
    particles: FloatingParticle[],
    screenX: number,
    groundY: number,
    scalePx: number,
    glyph: string,
  ): void {
    particles.push({
      x: screenX + Math.cos(this.heading) * scalePx * 0.24,
      y: groundY - scalePx * 0.88,
      vx: (this.rng() - 0.5) * 10,
      vy: -15 - this.rng() * 6,
      life: 0,
      maxLife: 1.1,
      glyph,
      subtle: false,
      kind: "spark",
    });
  }

  onEvent(event: CharacterWorldEvent): void {
    if (event.type === "prop_spawned" && event.prop.kind === "ball") {
      this.dayPhase = event.dayPhase;
      const react = this.spec.behavior?.ballReaction ?? "curious";
      if (react === "fetch") {
        this.ballPhase = "alert";
        this.ballTimer =
          event.dayPhase === "day" ? 0.06 : event.dayPhase === "night" ? 0.42 : 0.16;
        this.behavior = event.dayPhase === "day" ? "zoomies" : "trot";
        this.wagBoost = event.dayPhase === "day" ? 0.95 : 0.65;
      } else if (react === "bat") {
        this.ballPhase = "stalk";
        this.ballTimer = 0.62;
        this.behavior = "trot";
        this.wagBoost = 0.7;
      } else if (react === "curious") {
        this.ballPhase = "alert";
        this.ballTimer = 0.35;
        this.behavior = "trot";
      } else if (react === "flee") {
        this.targetX = event.prop.x > 0.5 ? 0.2 : 0.8;
        this.targetZ = clamp(this.z + (this.rng() - 0.5) * 0.3, 0.2, 0.8);
        this.setBehavior("zoomies", 2.8);
      }
    } else if (event.type === "pet") {
      this.petTimer = 2.6;
      this.wagBoost = 1.0;
      if (this.behavior === "nap") this.setBehavior("sit", 5.5);
      const glyphs = this.spec.behavior?.petGlyphs ?? ["*"];
      const glyph = glyphs[Math.floor(this.rng() * glyphs.length)] ?? "*";
      this.emitSpark(event.particles, event.screenX, event.screenY, this.lastScalePx || 78, glyph);
    } else if (event.type === "day_phase_changed") {
      if (!this.isVisitor && this.ballPhase === "idle" && this.social.playMode === "none") {
        if (event.next === "night" && this.behavior !== "nap") {
          this.behaviorTimer = Math.min(this.behaviorTimer, 2.2);
        } else if (event.next !== "night" && this.behavior === "nap") {
          this.behaviorTimer = Math.min(this.behaviorTimer, 1.4);
        }
      }
    }
  }

  getScalePx(width: number, height: number, space: SceneSpace): number {
    const s = space.getActorScalePx(width, height, this.z, this.size * this.getSizeScale());
    this.lastScalePx = s;
    return s;
  }

  getBounds(viewport: ViewportMetrics, space: SceneSpace): ActorBounds {
    const scalePx = this.getScalePx(viewport.cssW, viewport.cssH, space);
    const baseY = this.computeBaseScreenY(scalePx, viewport.cssH, space);
    const liftPx = this.computeScreenLiftPx(baseY, viewport.cssH);
    const jumpPx = this.spec.locomotion === "swim" || this.swimBlend > 0.5 ? 0 : this.jumpOffset * scalePx * 0.4;
    return {
      screenX: this.x * viewport.cssW,
      groundY: baseY,
      centerY: baseY - liftPx - jumpPx - scalePx * 0.44,
      scalePx,
      hitRadiusPx: scalePx * (this.spec.bounds?.hitRadius ?? 0.5),
      overlapRadiusPx: scalePx * (this.spec.bounds?.overlapRadius ?? 0.68),
    };
  }

  applyOverlapNudge(
    dxNorm: number,
    dzNorm: number,
    viewport: ViewportMetrics,
    space: SceneSpace,
  ): void {
    if (
      this.perchPhase === "perched" ||
      this.perchPhase === "jumping_up" ||
      this.perchPhase === "jumping_down" ||
      (this.spec.locomotion === "hover" && (this.supportLiftNorm > 0 || this.airLiftNorm > 0.08))
    ) {
      return;
    }
    const yardW = Math.max(1, viewport.cssW);
    const yardH = Math.max(1, viewport.cssH * Math.max(0.05, space.floorBottomY - space.horizonY));
    const s = this.getScalePx(viewport.cssW, viewport.cssH, space);
    const zSlope = space.getZSlope(this.z);
    const mX = clamp((s * 0.34) / yardW, 0.05, 0.16);
    const [zMin, zMax] = this.resolveTerrainZBounds(space);
    const prevX = this.x;
    const prevZ = this.z;
    this.x = clamp(this.x + dxNorm, mX, 1 - mX);
    this.z = clamp(this.z + dzNorm, zMin, zMax);
    this.worldX += ((this.x - prevX) * yardW) / Math.max(1, s);
    this.worldZ += ((this.z - prevZ) * yardH * zSlope) / Math.max(1, s * 0.8);
  }

  getPropAttachPoint(
    propKind: string,
    viewport: ViewportMetrics,
    space: SceneSpace,
  ): { x: number; z: number; h: number } | null {
    if (propKind !== "ball") return null;
    const s = this.getScalePx(viewport.cssW, viewport.cssH, space);
    const pose = this.computePose();
    const ch = Math.cos(pose.heading);
    const sh = Math.sin(pose.heading);
    const yardH = Math.max(1, viewport.cssH * Math.max(0.05, space.floorBottomY - space.horizonY));
    const mouthX = pose.head.x + 0.25;
    const mouthZ = pose.head.z;
    const wx = mouthX * ch - mouthZ * sh;
    const wz = mouthX * sh + mouthZ * ch;
    return {
      x: this.x + (wx * s) / Math.max(1, viewport.cssW),
      z: this.z + (wz * 0.72 * s) / yardH,
      h: Math.max(0.02, (pose.head.y - 0.05) * (s / Math.max(1, viewport.cssH))),
    };
  }

  update(ctx: CharacterUpdateContext): void {
    const { dt, viewport, space, contain, peers, pointer, props, particles, dayPhase } = ctx;
    const width = viewport.cssW;
    const height = viewport.cssH;

    this.time += dt;
    this.dayPhase = dayPhase;
    this.petTimer = Math.max(0, this.petTimer - dt);
    this.wagBoost = Math.max(0, this.wagBoost - dt * 0.38);

    const scalePx = this.getScalePx(width, height, space);
    this.lastScalePx = scalePx;
    this.lastCssH = height;
    const screenX = this.x * width;
    const groundY = this.computeBaseScreenY(scalePx, height, space);
    const screenLiftPx = this.computeScreenLiftPx(groundY, height);
    const yardW = Math.max(1, width);
    const yardH = Math.max(1, height * Math.max(0.05, space.floorBottomY - space.horizonY));
    const zSlope = space.getZSlope(this.z);
    this.lastSpace = space;
    this.lastPeers = peers;

    const wz = space.waterZone;
    const inWater = space.isPointInWater
      ? space.isPointInWater(this.x, this.z, this.time)
      : wz?.mode === "all";
    if (!this.waterDepthCheckInit) {
      this.waterDepthCheckInit = true;
      if (wz?.mode === "front" && this.spec.locomotion === "swim" && !inWater) {
        const shoreZ = space.shoreZAt ? space.shoreZAt(this.x, this.time) : wz.shoreZ;
        this.z = clamp(Math.max(this.z, shoreZ + 0.14), 0.12, 0.9);
      }
      const inWaterNow = space.isPointInWater
        ? space.isPointInWater(this.x, this.z, this.time)
        : wz?.mode === "all";
      this.prevInWater = inWaterNow;
      if (this.spec.locomotion === "swim") {
        const [dy0, dy1] = this.resolveSwimDepthRange(space, scalePx, height);
        this.swimYNorm = clamp(this.swimYNorm, dy0, dy1);
        this.targetSwimY = clamp(this.targetSwimY, dy0, dy1);
      } else if (this.hasAquaticMode()) {
        this.swimBlend = inWaterNow ? 1 : 0;
        if (wz?.mode === "all") {
          const [dy0, dy1] = wz.depthRange ?? [0.22, 0.8];
          this.swimYNorm = clamp(this.swimYNorm, dy0, dy1);
        }
      }
    } else if (this.hasAquaticMode()) {
      if (inWater !== this.prevInWater && wz?.mode === "front") {
        this.prevInWater = inWater;
        for (let s = 0; s < 4; s++) {
          particles.push({
            x: screenX + (this.rng() - 0.5) * scalePx * 0.35,
            y: groundY - scalePx * 0.08,
            vx: (this.rng() - 0.5) * 16,
            vy: -14 - this.rng() * 12,
            life: 0,
            maxLife: 0.45 + this.rng() * 0.25,
            glyph: s % 2 === 0 ? "~" : "*",
            subtle: true,
            kind: "bubble",
          });
        }
      }
      const wantSwim = inWater && (wz?.mode === "all" || this.napBlend < 0.72) ? 1 : 0;
      this.swimBlend = lerp(this.swimBlend, wantSwim, 1 - Math.exp(-6.5 * dt));
    }

    this.paceTimer -= dt;
    if (this.paceTimer <= 0) {
      this.paceTimer = 1.6 + this.rng() * 2.4;
      this.paceMult = this.samplePaceMult();
    }

    this.blinkTimer -= dt;
    if (this.blinkTimer <= 0) {
      this.blinkDuration = 0.14;
      this.blinkTimer = 2.8 + this.rng() * 4.4;
    }
    if (this.blinkDuration > 0) this.blinkDuration = Math.max(0, this.blinkDuration - dt);

    this.earTwitchTimer -= dt;
    if (this.earTwitchTimer <= 0) this.earTwitchTimer = 3.2 + this.rng() * 5.6;

    if (!this.hopActive && (this.jumpOffset > 0 || this.jumpVel > 0)) {
      this.jumpVel -= 5.2 * dt;
      this.jumpOffset += this.jumpVel * dt;
      if (this.jumpOffset <= 0) {
        this.jumpOffset = 0;
        this.jumpVel = 0;
      }
    }

    let desiredSpeed = 0;
    let desiredHeading = this.heading;
    let hasSteerGoal = false;
    let targetLookPitch = 0;
    let targetLookYaw = 0;
    let wantDip = 0;
    let wantStalk = 0;
    let minTurnRadius = this.spec.behavior?.minTurnRadius ?? 0.82;

    const ball = props.find((p): p is BallProp => p.kind === "ball") ?? null;
    const ballReact = this.spec.behavior?.ballReaction ?? "curious";
    if (
      (!ball || !ball.active || (ballReact === "bat" && ball.caughtBy !== null)) &&
      this.ballPhase !== "idle"
    ) {
      this.ballPhase = "idle";
    }
    if (this.social.playMode !== "none" && this.ballPhase !== "idle") {
      this.ballPhase = "idle";
    }

    if (ball && ball.active && this.ballPhase !== "idle") {
      const dxBall = (ball.x - this.x) * yardW;
      const dzBall = ((ball.z - this.z) * yardH * zSlope) / 0.8;
      const distBall = Math.hypot(dxBall, dzBall);
      const angleToBall = Math.atan2(dzBall, dxBall);
      targetLookYaw = clamp(angleDiff(angleToBall, this.heading) * 0.72, -0.62, 0.62);
      targetLookPitch = clamp(ball.h * 1.8 - 0.12, -0.35, 0.42);

      if (this.ballPhase === "alert" || this.ballPhase === "stalk") {
        this.ballTimer -= dt;
        wantStalk = this.ballPhase === "stalk" ? 1 : 0;
        desiredSpeed = 0;
        desiredHeading = angleToBall;
        hasSteerGoal = true;
        if (this.ballTimer <= 0) {
          this.ballPhase = this.ballPhase === "stalk" ? "pounce" : "chasing";
        }
      } else if (this.ballPhase === "chasing" || this.ballPhase === "pounce") {
        minTurnRadius = 0.56;
        const predX = clamp(ball.x + ball.vx * 0.22, 0.08, 0.92);
        const predZ = clamp(ball.z + ball.vz * 0.22, 0.1, 0.92);
        const pdx = (predX - this.x) * yardW;
        const pdz = ((predZ - this.z) * yardH * zSlope) / 0.8;
        const pDist = Math.hypot(pdx, pdz);
        desiredHeading = Math.atan2(pdz, pdx);
        hasSteerGoal = true;

        if (ballReact === "curious") {
          if (distBall < scalePx * 0.85) {
            this.jumpVel = 0.85;
            this.emitSpark(particles, screenX, groundY, scalePx, this.spec.behavior?.voiceGlyph ?? "!");
            this.ballPhase = "admire";
            this.ballTimer = 2.6;
            this.behavior = "sit";
          } else {
            desiredSpeed = this.cruiseSpeed * 1.1;
            this.behavior = "trot";
          }
        } else if (distBall < scalePx * 0.44 && ball.h < 0.14) {
          if (ballReact === "bat") {
            this.jumpVel = 0.92;
            const kickAngle = this.heading + (this.rng() - 0.5) * 0.95;
            ball.kick(Math.cos(kickAngle) * 0.78, Math.sin(kickAngle) * 0.65, 0.42);
            this.emitSpark(particles, screenX, groundY, scalePx, this.spec.behavior?.voiceGlyph ?? "*");
            this.ballPhase = "admire";
            this.ballTimer = 2.0;
            this.behavior = "sit";
          } else {
            this.ballPhase = "pickup";
            this.ballTimer = 0.26;
            desiredSpeed = 0;
          }
        } else {
          const brake = clamp(pDist / scalePx, 0.38, 1.0);
          desiredSpeed = (pDist > scalePx * 0.85 ? (this.spec.behavior?.zoomiesSpeed ?? 1.98) : 1.25) * brake;
          this.behavior = desiredSpeed > 1.28 ? "zoomies" : "trot";
        }
      } else if (this.ballPhase === "pickup") {
        this.ballTimer -= dt;
        desiredSpeed = 0;
        wantDip = 1;
        this.behavior = "trot";
        targetLookPitch = -0.52;
        if (this.ballTimer <= 0.1 && ball.caughtBy === null) {
          ball.caughtBy = this.id;
          ball.presented = false;
          ball.age = 0;
          this.wagBoost = 0.9;
        }
        if (this.ballTimer <= 0) {
          this.ballPhase = "returning";
          this.targetX = 0.5;
          this.targetZ = 0.72;
        }
      } else if (this.ballPhase === "returning") {
        minTurnRadius = 0.72;
        const rdx = (this.targetX - this.x) * yardW;
        const rdz = ((this.targetZ - this.z) * yardH * zSlope) / 0.8;
        const rDist = Math.hypot(rdx, rdz);
        if (rDist < scalePx * 0.4) {
          this.ballPhase = "presenting";
          this.ballTimer = 4.6;
          this.behavior = "sit";
          if (ball.caughtBy === this.id) {
            ball.caughtBy = null;
            ball.presented = true;
            ball.age = 0;
            const dropDist = (scalePx * 0.34) / yardW;
            const dropDistZ = (scalePx * 0.34 * 0.8) / (yardH * zSlope);
            ball.x = clamp(this.x + Math.cos(this.heading) * dropDist, 0.1, 0.9);
            ball.z = clamp(this.z + Math.sin(this.heading) * dropDistZ, 0.14, 0.92);
            ball.h = 0.08;
            ball.vx = Math.cos(this.heading) * 0.025;
            ball.vz = Math.sin(this.heading) * 0.025;
            ball.vh = 0.08;
          }
          this.emitSpark(particles, screenX, groundY, scalePx, this.spec.behavior?.voiceGlyph ?? "wan");
        } else {
          desiredHeading = Math.atan2(rdz, rdx);
          hasSteerGoal = true;
          desiredSpeed = 1.15 * clamp(rDist / (scalePx * 1.15), 0.36, 1.0);
          this.behavior = "trot";
        }
      } else if (this.ballPhase === "presenting" || this.ballPhase === "admire") {
        this.ballTimer -= dt;
        desiredSpeed = 0;
        this.behavior = "sit";
        wantDip = this.ballPhase === "presenting" && this.ballTimer > 4.25 ? 0.65 : 0;
        if (this.ballTimer <= 0) {
          if (this.ballPhase === "presenting") {
            ball.active = false;
            ball.presented = false;
          }
          this.ballPhase = "idle";
          this.pickNextBehavior();
        }
      }
    } else if (this.social.playMode !== "none") {
      this.wagBoost = Math.max(this.wagBoost, 0.8);
      const partner = this.social.playPartner;
      if (this.social.playMode === "leave") {
        const dxExit = (this.social.exitX - this.x) * yardW;
        const dzExit = ((0.46 - this.z) * yardH * zSlope) / 0.8;
        desiredHeading = Math.atan2(dzExit, dxExit);
        hasSteerGoal = true;
        desiredSpeed = 1.24;
        minTurnRadius = 0.42;
        this.behavior = "trot";
      } else if (this.isVisitor && !this.social.visitorEntered) {
        const entryX = this.x < 0.5 ? 0.24 : 0.76;
        const entryZ = clamp(partner ? partner.z : 0.52, 0.24, 0.76);
        desiredHeading = Math.atan2(((entryZ - this.z) * yardH * zSlope) / 0.8, (entryX - this.x) * yardW);
        hasSteerGoal = true;
        desiredSpeed = 1.2;
        this.behavior = "trot";
        if (this.x >= 0.18 && this.x <= 0.82) this.social.visitorEntered = true;
      } else if (partner) {
        const partnerScale = partner.getBounds(viewport, space).scalePx;
        const avgScale = (scalePx + partnerScale) * 0.5;
        const dxP = (partner.x - this.x) * yardW;
        const dzP = ((partner.z - this.z) * yardH * zSlope) / 0.8;
        const distP = Math.hypot(dxP, dzP);
        const angleToP = Math.atan2(dzP, dxP);
        targetLookYaw = clamp(angleDiff(angleToP, this.heading) * 0.7, -0.6, 0.6);

        if (this.social.playMode === "chase") {
          desiredHeading = angleToP;
          hasSteerGoal = true;
          desiredSpeed = distP > avgScale * 1.7 ? 1.85 : 1.05;
          this.behavior = desiredSpeed > 1.3 ? "zoomies" : "trot";
        } else if (this.social.playMode === "flee") {
          desiredHeading = angleToP + Math.PI;
          hasSteerGoal = true;
          desiredSpeed = 1.78;
          this.behavior = "zoomies";
        } else if (this.social.playMode === "orbit") {
          const targetR = avgScale * 1.78;
          const radialErr = clamp((distP - targetR) / (avgScale * 0.9), -0.9, 0.9);
          const tan = angleToP + this.social.playSign * (Math.PI * 0.5);
          desiredHeading = Math.atan2(Math.sin(tan) + Math.sin(angleToP) * radialErr, Math.cos(tan) + Math.cos(angleToP) * radialErr);
          hasSteerGoal = true;
          desiredSpeed = 1.1;
          this.behavior = "trot";
        } else {
          const maxD = avgScale * (this.social.playMode === "chill" ? 2.15 : 1.88);
          if (distP > maxD) {
            desiredHeading = angleToP;
            hasSteerGoal = true;
            desiredSpeed = clamp((distP - avgScale * 1.66) / (avgScale * 1.3), 0.36, 1.15);
            this.behavior = "trot";
          } else {
            desiredSpeed = 0;
            this.behavior = this.social.playMode === "chill" ? "sit" : "stretch";
          }
        }
      }
    } else {
      this.behaviorTimer -= dt;
      if (this.behaviorTimer <= 0) this.pickNextBehavior();

      if (this.perchPhase === "approach") {
        if (
          this.ballPhase !== "idle" ||
          this.social.playMode !== "none" ||
          (this.hasAquaticMode() && inWater)
        ) {
          this.perchPhase = "none";
          this.activePerchId = null;
          this.pendingRestBehavior = null;
        } else {
          const dxPx = (this.perchTargetX - this.x) * yardW;
          const dzPx = ((this.perchTargetZ - this.z) * yardH * zSlope) / 0.8;
          const distPx = Math.hypot(dxPx, dzPx);
          if (distPx < Math.max(scalePx * 0.95, 18)) {
            this.perchPhase = "jumping_up";
            this.perchJumpT = 0;
            this.perchStartX = this.x;
            this.perchStartZ = this.z;
            this.perchStartLift = 0;
            if (distPx > 2) this.heading = Math.atan2(dzPx, dxPx);
          } else {
            desiredHeading = Math.atan2(dzPx, dxPx);
            hasSteerGoal = true;
            desiredSpeed = this.cruiseSpeed;
            this.behavior = "trot";
          }
        }
      } else if (this.perchPhase === "perched") {
        this.x = this.perchTargetX;
        this.z = this.perchTargetZ;
        this.supportLiftNorm = this.perchTargetLift;
        desiredSpeed = 0;
        if (
          this.behavior === "trot" ||
          this.behavior === "zoomies" ||
          this.behavior === "hop" ||
          this.ballPhase !== "idle" ||
          (this.social.playMode !== "none" && this.social.playMode !== "chill")
        ) {
          const [zMin, zMax] = this.resolveTerrainZBounds(space);
          this.perchPhase = "jumping_down";
          this.perchJumpT = 0;
          this.perchStartX = this.x;
          this.perchStartZ = this.z;
          this.perchStartLift = this.supportLiftNorm;
          this.supportLiftNorm = 0;
          this.perchLiftNorm = this.perchStartLift;
          const jumpOutDir = Math.cos(this.heading) >= 0 ? 1 : -1;
          this.perchTargetX = clamp(this.x + jumpOutDir * 0.08, 0.14, 0.86);
          this.perchTargetZ = clamp(this.z + 0.07, Math.max(0.12, zMin), Math.min(0.88, zMax));
        }
      } else if (
        this.behavior === "trot" ||
        this.behavior === "zoomies" ||
        (this.behavior === "hop" && this.isBoundMode())
      ) {
        const dxPx = (this.targetX - this.x) * yardW;
        const dzPx = ((this.targetZ - this.z) * yardH * zSlope) / 0.8;
        const distPx = Math.hypot(dxPx, dzPx);
        if (distPx < scalePx * 0.42) {
          if (
            (this.behavior === "zoomies" ||
              (this.isBoundMode() && (this.behavior === "hop" || this.behavior === "trot"))) &&
            this.behaviorTimer > 0.8
          ) {
            this.pickWanderTarget();
          } else {
            this.pickNextBehavior();
            if (
              this.perchPhase === "none" &&
              (this.behavior === "trot" ||
                this.behavior === "zoomies" ||
                (this.behavior === "hop" && this.isBoundMode()))
            ) {
              this.pickWanderTarget();
            }
          }
        } else {
          desiredHeading = Math.atan2(dzPx, dxPx);
          hasSteerGoal = true;
          const minArrive =
            this.behavior === "zoomies"
              ? 0.85
              : this.isBoundMode() && (this.behavior === "hop" || this.behavior === "trot")
                ? 0.72
                : 0.34;
          const arrive = clamp(distPx / (scalePx * 1.35), minArrive, 1.0);
          const aq = this.spec.rig.aquatic;
          const inAquaticSwim = Boolean(aq && this.swimBlend > 0.35);
          const aqCruise = aq?.swimSpeed
            ? lerp(aq.swimSpeed[0], aq.swimSpeed[1], clamp((this.paceMult - 0.72) / 0.76, 0, 1))
            : 1.45;
          let baseSpd =
            this.behavior === "zoomies"
              ? inAquaticSwim
                ? (aq?.swimZoomiesSpeed ?? 2.35)
                : (this.spec.behavior?.zoomiesSpeed ?? 1.72)
              : (inAquaticSwim ? lerp(this.cruiseSpeed, aqCruise, this.swimBlend) : this.cruiseSpeed) *
                this.paceMult;
          if (this.spec.locomotion === "hover" && this.glideBlend > 0.05) {
            baseSpd *= lerp(1, this.spec.rig.hover?.glideBoost ?? 1.28, this.glideBlend);
          }
          desiredSpeed = baseSpd * arrive;
        }
      } else if (this.behavior === "hop") {
        desiredSpeed = 0.28;
        if (this.jumpOffset === 0 && this.rng() < dt * 1.8) {
          this.jumpVel = 1.05;
        }
      }

      if (pointer && pointer.active && this.behavior !== "nap") {
        const dxPtr = pointer.x - screenX;
        const dyPtr = groundY - screenLiftPx - scalePx * 0.58 - pointer.y;
        if (Math.hypot(dxPtr, dyPtr) < scalePx * 3.4) {
          const ptrZ = space.screenYToZ(pointer.y, height);
          const ptrAngle = Math.atan2(((ptrZ - this.z) * yardH * zSlope) / 0.8, dxPtr);
          targetLookYaw = clamp(angleDiff(ptrAngle, this.heading) * 0.65, -0.58, 0.58);
          targetLookPitch = clamp(dyPtr / (scalePx * 1.8), -0.32, 0.32);
        }
      }
    }

    if (this.perchPhase === "perched" && this.ballPhase !== "idle") {
      const [zMin, zMax] = this.resolveTerrainZBounds(space);
      this.perchPhase = "jumping_down";
      this.perchJumpT = 0;
      this.perchStartX = this.x;
      this.perchStartZ = this.z;
      this.perchStartLift = this.supportLiftNorm;
      this.supportLiftNorm = 0;
      this.perchLiftNorm = this.perchStartLift;
      this.perchTargetX = clamp(this.x + (Math.cos(this.heading) >= 0 ? 0.08 : -0.08), 0.14, 0.86);
      this.perchTargetZ = clamp(this.z + 0.07, Math.max(0.12, zMin), Math.min(0.88, zMax));
    }

    if (
      desiredSpeed > 0.05 &&
      peers.length > 1 &&
      this.social.playMode !== "leave" &&
      this.perchPhase !== "jumping_up" &&
      this.perchPhase !== "jumping_down"
    ) {
      const myBounds = this.getBounds(viewport, space);
      const myCy = myBounds.centerY ?? groundY - scalePx * 0.44;
      const fhx = Math.cos(desiredHeading);
      const fhz = Math.sin(desiredHeading);
      let avoidX = 0;
      let avoidZ = 0;
      let yieldScale = 1.0;

      for (const peer of peers) {
        if (peer.id === this.id || peer.social?.playMode === "leave") continue;
        const pb = peer.getBounds(viewport, space);
        const pCy = pb.centerY ?? pb.groundY - pb.scalePx * 0.44;
        if (Math.abs(myCy - pCy) > (scalePx + pb.scalePx) * 0.62) continue;

        const isPartner = this.social.playPartner?.id === peer.id;
        const avgS = (scalePx + pb.scalePx) * 0.5;
        const toX = (peer.x - this.x) * yardW;
        const toZ = ((peer.z - this.z) * yardH * zSlope) / 0.8;
        const pSpd = (peer.speed ?? 0) * pb.scalePx * 0.42;
        const pH = peer.heading ?? 0;
        const predToX = toX + Math.cos(pH) * pSpd;
        const predToZ = toZ + Math.sin(pH) * pSpd;
        const dNow = Math.hypot(toX, toZ);
        const dPred = Math.hypot(predToX, predToZ);
        const usePred = dPred < dNow && pSpd > 1;
        const vX = usePred ? predToX : toX;
        const vZ = usePred ? predToZ : toZ;
        const d = Math.max(1, usePred ? dPred : dNow);
        const avoidRadius = avgS * (isPartner ? 0.95 : 2.1);

        if (d < avoidRadius) {
          const dot = (vX * fhx + vZ * fhz) / d;
          if (d > avgS * 1.12 && dot < -0.15) continue;
          const cross = fhx * vZ - fhz * vX;
          const sideSign = cross >= 0 ? 1 : -1;
          const tangX = (vZ / d) * sideSign;
          const tangZ = (-vX / d) * sideSign;
          const w = Math.pow(1 - d / avoidRadius, 1.15) * (d < avgS * 1.35 ? 2.4 : 1.35);
          avoidX += (tangX * 0.85 - (vX / d) * 0.45) * w;
          avoidZ += (tangZ * 0.85 - (vZ / d) * 0.45) * w;
          if (!isPartner && dot > 0.55 && d < avgS * 1.45) {
            yieldScale = Math.min(yieldScale, clamp((d - avgS * 0.72) / (avgS * 0.75), 0.25, 1.0));
          }
        }
      }
      if (avoidX !== 0 || avoidZ !== 0) {
        desiredHeading = Math.atan2(fhz + avoidZ, fhx + avoidX);
        hasSteerGoal = true;
        desiredSpeed *= yieldScale;
      }
    }

    const skipHorizontalContain =
      this.isVisitor && (this.social.playMode === "leave" || !this.social.visitorEntered);
    const fetchingOrStalking =
      this.ballPhase !== "idle" &&
      this.ballPhase !== "presenting" &&
      this.ballPhase !== "admire";
    let restingPose =
      this.perchPhase === "perched" ||
      (this.perchPhase === "none" &&
        (this.behavior === "nap" ||
          this.behavior === "sit" ||
          this.behavior === "sniff" ||
          this.ballPhase === "presenting"));

    let stopAtDepthZ: number | null = null;
    if (
      ballReact === "fetch" &&
      this.ballPhase === "chasing" &&
      ball &&
      ball.active &&
      ball.caughtBy === null &&
      ball.h < 0.1 &&
      Math.abs(ball.x - this.x) < 0.12 &&
      Math.abs(ball.z - this.z) < 0.08
    ) {
      const travelPreview = this.speed * dt * scalePx;
      const nextZ = this.z + (Math.sin(this.heading) * travelPreview * 0.8) / (yardH * zSlope);
      if (this.z <= ball.z + 0.03 && nextZ > ball.z) stopAtDepthZ = ball.z;
    }

    const hovSpec = this.spec.rig.hover;
    const hoverTargetSupport =
      this.spec.locomotion === "hover" && this.activePerchId ? this.perchTargetLift : 0;
    const hoverWantsFlight =
      this.spec.locomotion === "hover" &&
      hovSpec &&
      (hovSpec.canPerch === false ||
        this.behavior === "trot" ||
        this.behavior === "zoomies" ||
        this.behavior === "hop" ||
        this.ballPhase === "chasing" ||
        this.social.playMode === "chase" ||
        this.social.playMode === "flee" ||
        this.social.playMode === "orbit" ||
        this.social.playMode === "leave");

    const suspHeadingErr = hasSteerGoal ? Math.abs(angleDiff(desiredHeading, this.heading)) : 0;
    const susp =
      this.perchPhase === "jumping_up" || this.perchPhase === "jumping_down"
        ? { active: false, isBoundStyle: false }
        : this.shouldUseSuspension(desiredSpeed, suspHeadingErr);
    const boundingNow = susp.active;
    let targetBodyPitch = 0;
    let targetBankRoll = 0;
    let effectiveDesiredSpeed = desiredSpeed;

    if (
      this.spec.locomotion === "hover" &&
      this.activePerchId &&
      (this.ballPhase !== "idle" ||
        (this.social.playMode !== "none" && this.social.playMode !== "chill"))
    ) {
      this.activePerchId = null;
      this.perchTargetLift = 0;
    }

    const perchDistNorm =
      this.spec.locomotion === "hover" && this.activePerchId
        ? Math.hypot(this.perchTargetX - this.x, this.perchTargetZ - this.z)
        : 0;

    if (this.spec.locomotion === "hover" && hovSpec) {
      const [hy0] = hovSpec.flightAltitudeRange ?? [0.16, 0.44];
      if (hoverWantsFlight && this.airLiftNorm < hy0 * 0.72) {
        effectiveDesiredSpeed = Math.max(effectiveDesiredSpeed, this.cruiseSpeed * 1.08);
        hasSteerGoal = true;
      } else if (!hoverWantsFlight && this.activePerchId && this.supportLiftNorm === 0) {
        restingPose = false;
        const pdx = (this.perchTargetX - this.x) * yardW;
        const pdz = ((this.perchTargetZ - this.z) * yardH * zSlope) / 0.8;
        if (perchDistNorm > 0.075) {
          this.behaviorTimer = Math.max(this.behaviorTimer, 1.5);
          desiredHeading = Math.atan2(pdz, pdx);
          hasSteerGoal = true;
          effectiveDesiredSpeed = this.cruiseSpeed * (perchDistNorm > 0.22 ? 1.08 : 0.72);
        } else {
          if (perchDistNorm > 0.008) {
            desiredHeading = Math.atan2(pdz, pdx);
            hasSteerGoal = true;
          }
          effectiveDesiredSpeed = Math.min(effectiveDesiredSpeed, this.cruiseSpeed * 0.32);
        }
      } else if (!hoverWantsFlight && this.airLiftNorm > hoverTargetSupport + 0.025) {
        restingPose = false;
        const excess = this.airLiftNorm - hoverTargetSupport;
        effectiveDesiredSpeed = Math.max(
          effectiveDesiredSpeed,
          this.cruiseSpeed * (excess > 0.07 ? 0.86 : 0.44),
        );
        if (wz?.mode === "front" && inWater) {
          const landZ = Math.max(
            0.14,
            (space.shoreZAt ? space.shoreZAt(this.x, this.time) : wz.shoreZ) - 0.12,
          );
          desiredHeading = Math.atan2(((landZ - this.z) * yardH * zSlope) / 0.8, 0);
          hasSteerGoal = true;
        }
      }
    }

    if (susp.active) {
      const prevHopActive = this.hopActive;
      this.hopActive = true;
      this.hopIsBoundStyle = susp.isBoundStyle;
      if (!prevHopActive) {
        this.hopCycle = susp.isBoundStyle ? 0.08 : 0.14;
      }
      const c = this.hopCycle;
      if (susp.isBoundStyle) {
        if (c >= 0.16 && c < 0.28) {
          this.speed = Math.max(this.speed, desiredSpeed * 1.32);
        }
        effectiveDesiredSpeed =
          c >= 0.16 && c < 0.58 ? desiredSpeed * 1.42 : desiredSpeed * 0.92;
      } else {
        if (c >= 0.02 && c < 0.34) {
          this.speed = Math.max(this.speed, desiredSpeed * 1.05);
          effectiveDesiredSpeed = desiredSpeed * 1.18;
        } else if (c >= 0.34 && c < 0.56) {
          effectiveDesiredSpeed = desiredSpeed * 1.12;
        } else {
          effectiveDesiredSpeed = desiredSpeed * 0.96;
        }
      }
      this.jumpVel = 0;
    } else {
      this.hopActive = false;
      this.hopIsBoundStyle = false;
      this.hopCycle = 0;
    }

    let movedBL = 0;
    const gallopThr = this.gaitParams?.gallopThreshold;
    const gallopIntended =
      this.spec.locomotion === "quadruped" &&
      !this.isBoundMode() &&
      (this.behavior === "zoomies" ||
        (gallopThr !== undefined && desiredSpeed >= gallopThr * 0.9));
    // Apply fast pivot turn when galloping or chasing so 180° turnarounds don't stall into walking circles.
    const pivotFloor =
      boundingNow || gallopIntended || fetchingOrStalking ? 3.6 : undefined;
    if (this.perchPhase === "jumping_up") {
      this.perchJumpT = Math.min(1, this.perchJumpT + dt / 0.42);
      const t = this.perchJumpT;
      const smooth = t * t * (3 - 2 * t);
      const prevX = this.x;
      const prevZ = this.z;
      this.x = lerp(this.perchStartX, this.perchTargetX, smooth);
      this.z = lerp(this.perchStartZ, this.perchTargetZ, smooth);
      this.worldX += ((this.x - prevX) * yardW) / Math.max(1, scalePx);
      this.worldZ += ((this.z - prevZ) * yardH * zSlope) / Math.max(1, scalePx * 0.8);
      this.perchLiftNorm = lerp(0, this.perchTargetLift, smooth);
      this.jumpOffset = Math.sin(t * Math.PI) * 0.24;
      targetBodyPitch = Math.cos(t * Math.PI) * 0.28;
      this.speed = 0.85;
      if (t >= 1) {
        this.perchPhase = "perched";
        this.supportLiftNorm = this.perchTargetLift;
        this.perchLiftNorm = 0;
        this.jumpOffset = 0;
        this.speed = 0;
        this.behavior = this.pendingRestBehavior ?? "sit";
        this.pendingRestBehavior = null;
        this.behaviorTimer = 5.5 + this.rng() * 5.5;
        this.snapFeetUnderBody();
      }
    } else if (this.perchPhase === "jumping_down") {
      this.perchJumpT = Math.min(1, this.perchJumpT + dt / 0.38);
      const t = this.perchJumpT;
      const smooth = t * t * (3 - 2 * t);
      const prevX = this.x;
      const prevZ = this.z;
      this.x = lerp(this.perchStartX, this.perchTargetX, smooth);
      this.z = lerp(this.perchStartZ, this.perchTargetZ, smooth);
      this.worldX += ((this.x - prevX) * yardW) / Math.max(1, scalePx);
      this.worldZ += ((this.z - prevZ) * yardH * zSlope) / Math.max(1, scalePx * 0.8);
      this.perchLiftNorm = lerp(this.perchStartLift, 0, smooth);
      this.jumpOffset = Math.sin(t * Math.PI) * 0.18;
      targetBodyPitch = -Math.sin(t * Math.PI) * 0.24;
      this.speed = 0.78;
      if (t >= 1) {
        this.perchPhase = "none";
        this.activePerchId = null;
        this.perchLiftNorm = 0;
        this.supportLiftNorm = 0;
        this.jumpOffset = 0;
        this.snapFeetUnderBody();
      }
    } else {
      movedBL = stepBicycleArc(
        this,
        {
          desiredSpeed: effectiveDesiredSpeed,
          desiredHeading,
          hasSteerGoal,
          minTurnRadius,
          pivotTurnFloor: pivotFloor,
          turnFirstThreshold: fetchingOrStalking ? 1.0 : undefined,
          restingPose,
          contain,
          skipHorizontalContain,
          isVisitor: this.isVisitor,
          stopAtDepthZ,
          zBounds: this.resolveTerrainZBounds(space),
        },
        dt,
        viewport,
        space,
        scalePx,
      );
    }

    if (this.hopActive) {
      const suspP = this.resolveSuspensionParams(this.hopIsBoundStyle);
      const prevCycle = this.hopCycle;
      const strideLenBL = (this.hopIsBoundStyle ? 1.55 : 1.7) * suspP.stride;
      const inAir = this.jumpOffset > 0.015;
      const phaseStep =
        movedBL > 0.001 ? movedBL / strideLenBL : inAir ? 0.65 * dt : 0;
      this.hopCycle = (this.hopCycle + phaseStep) % 1;
      const t = this.hopCycle;
      if (this.hopIsBoundStyle) {
        if (t >= 0.26 && t < 0.62) {
          const ft = (t - 0.26) / 0.36;
          const hopH = suspP.height * (this.behavior === "zoomies" ? 1.15 : 1.0);
          this.jumpOffset = Math.sin(ft * Math.PI) * hopH;
          targetBodyPitch = Math.cos(ft * Math.PI) * suspP.pitchAmp;
        } else if (t < 0.26) {
          this.jumpOffset = 0;
          targetBodyPitch = suspP.pitchAmp * (0.25 + (t / 0.26) * 0.55);
        } else {
          this.jumpOffset = 0;
          targetBodyPitch = -suspP.pitchAmp * 0.38 * (1 - (t - 0.62) / 0.38);
          if (prevCycle < 0.62 && prevCycle >= 0.26 && this.rng() < 0.55) {
            particles.push({
              x: screenX - Math.cos(this.heading) * scalePx * 0.18,
              y: groundY - 2,
              vx: -Math.cos(this.heading) * (8 + this.rng() * 6),
              vy: -5 - this.rng() * 4,
              life: 0,
              maxLife: 0.36,
              glyph: ".",
              subtle: true,
              kind: "dust",
            });
          }
        }
      } else {
        if (t >= 0.3 && t < 0.56) {
          const extFt = (t - 0.3) / 0.26;
          this.jumpOffset = Math.sin(extFt * Math.PI) * suspP.height * 0.85;
        } else if (t >= 0.84) {
          const gathFt = (t - 0.84) / 0.16;
          this.jumpOffset = Math.sin(gathFt * Math.PI) * suspP.height * 0.36;
        } else {
          this.jumpOffset = 0;
        }
        const rock = Math.sin((t - 0.46) * Math.PI * 2);
        targetBodyPitch = -rock * suspP.pitchAmp * 0.95;
        const hitDust =
          (prevCycle < 0.32 && t >= 0.32) || (prevCycle < 0.52 && t >= 0.52);
        if (hitDust && this.rng() < 0.45) {
          particles.push({
            x: screenX - Math.cos(this.heading) * scalePx * 0.22,
            y: groundY - 2,
            vx: -Math.cos(this.heading) * (10 + this.rng() * 7),
            vy: -4 - this.rng() * 4,
            life: 0,
            maxLife: 0.36,
            glyph: ".",
            subtle: true,
            kind: "dust",
          });
        }
      }
    }

    const swimSpec = this.spec.rig.swim;
    const aqSpec = this.spec.rig.aquatic;
    if (this.spec.locomotion === "swim" && swimSpec) {
      const [dy0, dy1] = this.resolveSwimDepthRange(space, scalePx, height);
      let goalY =
        this.behavior === "nap"
          ? clamp(dy1 - 0.05, dy0, dy1)
          : clamp(this.targetSwimY, dy0, dy1);
      if (ball && ball.active && this.ballPhase !== "idle") {
        goalY = clamp(space.zToScreenY(ball.z, height) / Math.max(1, height), dy0, dy1);
      }
      const maxVy = (swimSpec.verticalSpeed ?? 0.22) * (this.behavior === "zoomies" ? 1.5 : 1.0);
      const wantVy = clamp((goalY - this.swimYNorm) * 1.7, -maxVy, maxVy);
      this.swimVy = lerp(this.swimVy, wantVy, 1 - Math.exp(-3.4 * dt));
      this.swimYNorm = clamp(this.swimYNorm + this.swimVy * dt, dy0, dy1);
      targetBodyPitch = clamp(-this.swimVy * (swimSpec.pitchGain ?? 2.1), -0.45, 0.45);
      targetBankRoll = clamp(this.turnRate * (swimSpec.bankGain ?? 0.18), -0.25, 0.25);
    } else if (aqSpec && this.swimBlend > 0.05) {
      if (wz?.mode === "all") {
        const [dy0, dy1] = wz.depthRange ?? [0.22, 0.8];
        const goalY = clamp(this.targetSwimY, dy0, dy1);
        const maxVy = aqSpec.verticalSpeed ?? 0.26;
        const wantVy = clamp((goalY - this.swimYNorm) * 1.6, -maxVy, maxVy);
        this.swimVy = lerp(this.swimVy, wantVy, 1 - Math.exp(-3.4 * dt));
        this.swimYNorm = clamp(this.swimYNorm + this.swimVy * dt, dy0, dy1);
        targetBodyPitch = lerp(
          targetBodyPitch,
          clamp(-this.swimVy * (aqSpec.pitchGain ?? 1.6), -0.38, 0.38),
          this.swimBlend,
        );
      } else {
        targetBodyPitch = lerp(targetBodyPitch, Math.cos(this.time * 2.5) * 0.08, this.swimBlend);
      }
      targetBankRoll = lerp(
        targetBankRoll,
        clamp(this.turnRate * (aqSpec.bankGain ?? 0.22), -0.28, 0.28),
        this.swimBlend,
      );
    }

    if (this.spec.locomotion === "hover" && hovSpec) {
      const [hy0, hy1] = hovSpec.flightAltitudeRange ?? [0.16, 0.44];
      const wantsFlight = Boolean(hoverWantsFlight);
      if (wantsFlight && this.supportLiftNorm > 0) {
        this.airLiftNorm += this.supportLiftNorm;
        this.supportLiftNorm = 0;
        this.activePerchId = null;
      }
      if (!wantsFlight && this.supportLiftNorm > 0) {
        const pull = 1 - Math.exp(-8.0 * dt);
        this.x = lerp(this.x, this.perchTargetX, pull);
        this.z = lerp(this.z, this.perchTargetZ, pull);
        this.airLiftNorm = 0;
        this.airVy = 0;
        this.speed = 0;
        this.wingFoldBlend = lerp(this.wingFoldBlend, 1, 1 - Math.exp(-5.5 * dt));
        this.glideBlend = 0;
        targetBodyPitch = 0;
        targetBankRoll = 0;
      } else {
        if (wantsFlight && this.targetAirLift < hy0) {
          this.targetAirLift = hy0 + this.rng() * Math.max(0.04, hy1 - hy0);
        }
        const approachingPerch = !wantsFlight && Boolean(this.activePerchId) && perchDistNorm > 0.075;
        const flareToPerch = !wantsFlight && Boolean(this.activePerchId) && perchDistNorm <= 0.075;
        const waitWater = !wantsFlight && !this.activePerchId && wz?.mode === "front" && inWater;
        let goalLift = wantsFlight ? clamp(this.targetAirLift, hy0, hy1) : hoverTargetSupport;
        if (approachingPerch) {
          goalLift = hoverTargetSupport + clamp((perchDistNorm - 0.04) * 0.65, 0.04, 0.26);
        } else if (waitWater) {
          goalLift = Math.max(goalLift, 0.08);
        }
        const baseLiftSpd =
          (hovSpec.verticalSpeed ?? 0.24) * (this.behavior === "zoomies" ? 1.45 : 1.0);
        const maxLiftSpd =
          wantsFlight && this.airLiftNorm < hy0 * 0.72
            ? baseLiftSpd * 1.32
            : !wantsFlight
              ? baseLiftSpd * 1.15
              : baseLiftSpd;
        const kp = wantsFlight && this.airLiftNorm < hy0 * 0.72 ? 2.6 : 2.1;
        const wantVy = clamp((goalLift - this.airLiftNorm) * kp, -maxLiftSpd, maxLiftSpd);
        this.airVy = lerp(this.airVy, wantVy, 1 - Math.exp(-4.2 * dt));
        this.airLiftNorm = clamp(this.airLiftNorm + this.airVy * dt, hoverTargetSupport, hy1 + 0.18);

        if (flareToPerch) {
          this.speed *= Math.exp(-5.0 * dt);
          const pull = 1 - Math.exp(-6.5 * dt);
          const prevX = this.x;
          const prevZ = this.z;
          this.x = lerp(this.x, this.perchTargetX, pull);
          this.z = lerp(this.z, this.perchTargetZ, pull);
          this.worldX += ((this.x - prevX) * yardW) / Math.max(1, scalePx);
          this.worldZ += ((this.z - prevZ) * yardH * zSlope) / Math.max(1, scalePx * 0.8);
        }

        const excess = this.airLiftNorm - hoverTargetSupport;
        const canTouchdown = !wantsFlight && !approachingPerch && !waitWater;
        if (canTouchdown && excess < 0.025 && (!this.activePerchId || perchDistNorm < 0.04)) {
          this.speed *= Math.exp(-6.0 * dt);
          if (hoverTargetSupport > 0 && excess < 0.018 && perchDistNorm < 0.025 && this.wingFoldBlend > 0.65) {
            this.supportLiftNorm = hoverTargetSupport;
            this.airLiftNorm = 0;
          }
        }
        const wantFold = canTouchdown && excess < 0.055 && (!this.activePerchId || perchDistNorm < 0.06) ? 1 : 0;
        this.wingFoldBlend = lerp(this.wingFoldBlend, wantFold, 1 - Math.exp(-5.5 * dt));

        const glideThr = hovSpec.glideThreshold ?? 0.025;
        const isGliding = wantsFlight && (this.airVy < -glideThr || this.glideBlend > 0.5 && this.airVy < 0.01);
        this.glideBlend = lerp(this.glideBlend, isGliding ? 1 : 0, 1 - Math.exp(-3.8 * dt));

        if (!wantsFlight && excess > 0.01) {
          const flareBlend = clamp(1 - excess / 0.09, 0, 1) * clamp(this.speed / 0.35, 0, 1);
          targetBodyPitch = clamp(
            this.airVy * (hovSpec.pitchGain ?? 1.1) + flareBlend * 0.24,
            -0.28,
            0.32,
          );
        } else if (wantsFlight && this.airLiftNorm < hy0 * 0.72) {
          targetBodyPitch = clamp(this.airVy * (hovSpec.pitchGain ?? 1.15) + 0.14, -0.22, 0.32);
        } else if (wantsFlight) {
          targetBodyPitch = clamp(
            this.airVy * (hovSpec.pitchGain ?? 1.15) - this.glideBlend * 0.06,
            -0.28,
            0.28,
          );
        } else {
          targetBodyPitch = 0;
        }
        targetBankRoll =
          wantsFlight && excess > 0.05
            ? clamp(this.turnRate * (hovSpec.bankGain ?? 0.24), -0.34, 0.34)
            : 0;
      }
    }

    const pitchRate = this.hopActive ? 14.0 : 7.5;
    this.bodyPitch = lerp(this.bodyPitch, targetBodyPitch, 1 - Math.exp(-pitchRate * dt));
    this.bankRoll = lerp(this.bankRoll, targetBankRoll, 1 - Math.exp(-6.0 * dt));

    if (this.feet && this.gaitParams) {
      if (this.hopActive || this.perchPhase === "jumping_up" || this.perchPhase === "jumping_down") {
        this.snapFeetUnderBody();
      } else {
        const isResting =
          this.sitBlend > 0.5 ||
          this.napBlend > 0.5 ||
          this.stretchBlend > 0.5 ||
          this.stalkBlend > 0.5;
        updateQuadrupedFeet(this.feet, this, dt, movedBL, isResting, this.gaitParams);
      }
    } else if (
      this.spec.locomotion === "biped" ||
      this.spec.locomotion === "swim" ||
      this.spec.locomotion === "hover"
    ) {
      if (this.speed > 0.05) {
        this.gaitPhase =
          (this.gaitPhase + movedBL / Math.max(0.15, this.spec.rig.biped?.stepStride ?? 0.34)) % 1;
      }
    }

    this.particleTimer -= dt;
    if (this.particleTimer <= 0) {
      if ((this.spec.locomotion === "swim" || (this.hasAquaticMode() && this.swimBlend > 0.55)) && this.speed > 0.15) {
        this.particleTimer = 0.65 + this.rng() * 0.85;
        particles.push({
          x: screenX + Math.cos(this.heading) * scalePx * 0.38,
          y: groundY - scalePx * 0.36,
          vx: (this.rng() - 0.5) * 4,
          vy: -14 - this.rng() * 6,
          life: 0,
          maxLife: 1.5,
          glyph: this.rng() < 0.5 ? "o" : ".",
          subtle: true,
          kind: "bubble",
        });
      } else if (
        this.speed > 1.32 &&
        this.jumpOffset === 0 &&
        (this.spec.locomotion === "quadruped" || this.spec.locomotion === "biped")
      ) {
        this.particleTimer = 0.25 + this.rng() * 0.2;
        particles.push({
          x: screenX - Math.cos(this.heading) * scalePx * 0.3,
          y: groundY - 2,
          vx: -Math.cos(this.heading) * (13 + this.rng() * 9),
          vy: -4 - this.rng() * 5,
          life: 0,
          maxLife: 0.44,
          glyph: ".",
          subtle: true,
          kind: "dust",
        });
      } else if (this.behavior === "nap" && this.napBlend > 0.75) {
        this.particleTimer = 1.5 + this.rng() * 0.85;
        particles.push({
          x: screenX + Math.cos(this.heading) * scalePx * 0.42,
          y: groundY - screenLiftPx - scalePx * 0.54,
          vx: 5,
          vy: -12 - this.rng() * 3,
          life: 0,
          maxLife: 1.9,
          glyph: this.spec.behavior?.sleepGlyph ?? "z",
          subtle: true,
          kind: "sleep",
        });
      } else {
        this.particleTimer = 0.5;
      }
    }

    const blendRate = 1 - Math.exp(-4.7 * dt);
    const isStretch = this.behavior === "stretch" || this.behavior === "kyohi";
    this.sitBlend = lerp(this.sitBlend, this.behavior === "sit" ? 1 : 0, blendRate);
    this.napBlend = lerp(this.napBlend, this.behavior === "nap" ? 1 : 0, blendRate);
    this.sniffBlend = lerp(this.sniffBlend, this.behavior === "sniff" ? 1 : 0, blendRate);
    this.stretchBlend = lerp(this.stretchBlend, isStretch ? 1 : 0, blendRate);
    this.stalkBlend = lerp(this.stalkBlend, wantStalk, 1 - Math.exp(-8.5 * dt));
    this.dipBlend = lerp(this.dipBlend, wantDip, 1 - Math.exp(-9.0 * dt));
    this.runBlend = lerp(this.runBlend, clamp((this.speed - 1.2) / 0.58, 0, 1), 1 - Math.exp(-5.0 * dt));
    this.lookPitch = lerp(this.lookPitch, targetLookPitch, 1 - Math.exp(-6.0 * dt));
    this.lookYaw = lerp(this.lookYaw, targetLookYaw, 1 - Math.exp(-6.0 * dt));

    // Integrate tail/undulate phases incrementally by dt to prevent phase jumps when speed or state varies.
    const twoPiCap = Math.PI * 2048;
    const clampedSpd = Math.min(2.5, this.speed);
    let undulateRate = (2.1 + Math.min(2.4, this.speed) * 1.1) * (1 - this.napBlend * 0.88);
    if (this.spec.locomotion === "swim" && swimSpec) {
      undulateRate = swimSpec.undulateFreq * (0.65 + clampedSpd * 0.65);
    } else if (aqSpec && this.swimBlend > 0.01) {
      const aqRate = (aqSpec.undulateFreq ?? 4.4) * (0.6 + clampedSpd * 0.55);
      undulateRate = lerp(undulateRate, aqRate, this.swimBlend);
    }
    this.undulatePhaseAcc = (this.undulatePhaseAcc + undulateRate * dt) % twoPiCap;
    const wagIntensity = clamp(this.petTimer > 0 ? 1 : this.wagBoost, 0, 1);
    const wagRate = lerp(3.0, 8.8, wagIntensity) * (1 - this.napBlend * 0.85);
    this.tailWagPhase = (this.tailWagPhase + wagRate * dt) % twoPiCap;
    const swayRate = lerp(2.0, 5.8, this.stalkBlend) * (1 - this.napBlend * 0.85);
    this.tailSwayPhase = (this.tailSwayPhase + swayRate * dt) % twoPiCap;

    const wantTongue =
      this.ballPhase === "returning" || this.ballPhase === "pickup"
        ? 0
        : this.runBlend > 0.45 ||
            this.petTimer > 0 ||
            this.social.playMode === "chase" ||
            this.social.playMode === "flee"
          ? 1
          : 0;
    this.smoothTongue = lerp(this.smoothTongue, wantTongue, 1 - Math.exp(-5.5 * dt));
  }

  private pickNextBehavior(): void {
    const pickAndApply = (beh: string, dur: number) => {
      if (
        this.hasAquaticMode() &&
        this.lastSpace?.waterZone?.mode === "front" &&
        this.lastSpace.isPointInWater?.(this.x, this.z, this.time) &&
        (beh === "sit" || beh === "nap" || beh === "sniff")
      ) {
        this.setBehavior("trot", 3.5 + this.rng() * 2.5);
        const shoreZ = this.lastSpace.shoreZAt
          ? this.lastSpace.shoreZAt(this.x, this.time)
          : this.lastSpace.waterZone.shoreZ;
        this.targetX = 0.18 + this.rng() * 0.64;
        this.targetZ = clamp(0.16 + this.rng() * Math.max(0.05, shoreZ - 0.24), 0.12, Math.max(0.16, shoreZ - 0.08));
        return;
      }
      this.setBehavior(beh, dur);
    };

    const weights =
      this.spec.behavior?.dayWeights?.[this.dayPhase] ??
      this.spec.behavior?.dayWeights?.day;
    if (weights) {
      const entries = Object.entries(weights).filter(([, w]) => w > 0);
      const total = entries.reduce((acc, [, w]) => acc + w, 0);
      if (total > 0) {
        let pick = this.rng() * total;
        for (const [beh, w] of entries) {
          pick -= w;
          if (pick <= 0) {
            pickAndApply(beh, beh === "nap" ? 9 + this.rng() * 7 : 4.5 + this.rng() * 5);
            return;
          }
        }
      }
    }
    const r = this.rng();
    if (this.dayPhase === "night") {
      pickAndApply(r < 0.72 ? "nap" : r < 0.88 ? "sit" : "trot", 8 + this.rng() * 6);
    } else if (r < 0.5) {
      pickAndApply("trot", 5.5 + this.rng() * 5.5);
    } else if (r < 0.72) {
      pickAndApply("sit", 4 + this.rng() * 4);
    } else if (r < 0.86) {
      pickAndApply("sniff", 3 + this.rng() * 2.5);
    } else {
      pickAndApply("stretch", 3 + this.rng() * 1.2);
    }
  }

  computePose(): DataAnimalPose {
    const spineSpec = this.spec.rig.spine;
    const breathFreq =
      this.napBlend > 0.5 ? (spineSpec.napBreathFreq ?? 1.8) : (spineSpec.breathFreq ?? 2.8);
    const breath = Math.sin(this.time * breathFreq);
    const bAmp = spineSpec.breathAmp ?? 0.005;

    let bounceFront = 0;
    let bounceHind = 0;
    if (this.feet) {
      const frontLift = Math.max(this.feet[0].wy - this.pawY, this.feet[1].wy - this.pawY);
      const hindLift = Math.max(this.feet[2].wy - this.pawY, this.feet[3].wy - this.pawY);
      bounceFront = frontLift * 0.14;
      bounceHind = hindLift * 0.12;
    }

    const suspP = this.resolveSuspensionParams(this.hopIsBoundStyle);
    let hipXOffset = 0;
    let hipYOffset = -this.runBlend * 0.025;
    let chestXOffset = 0;
    let chestYOffset = -this.runBlend * 0.025;
    let headXOffset = this.runBlend * 0.03;
    let headYOffset = -this.runBlend * 0.03;
    let waistArchDelta = 0;
    if (this.hopActive) {
      if (this.hopIsBoundStyle) {
        const ext = Math.cos((this.hopCycle - 0.44) * Math.PI * 2);
        const crouchDrop =
          this.hopCycle < 0.26 ? Math.sin((this.hopCycle / 0.26) * Math.PI) : 0;
        const flexMag = Math.max(0.11, suspP.spineFlex * 1.15);
        hipXOffset = -ext * flexMag * 0.55;
        chestXOffset = ext * flexMag * 0.62;
        headXOffset += ext * flexMag * 0.72;
        hipYOffset -= crouchDrop * suspP.crouch;
        chestYOffset -= crouchDrop * suspP.crouch * 0.55;
        waistArchDelta = -ext * flexMag * 0.6;
      } else {
        const phaseAng = (this.hopCycle - 0.46) * Math.PI * 2;
        const ext = Math.cos(phaseAng);
        const rock = Math.sin(phaseAng);
        const flexMag = Math.max(0.09, suspP.spineFlex * 1.25);
        hipXOffset = -ext * flexMag * 0.68;
        chestXOffset = ext * flexMag * 0.72;
        headXOffset += ext * flexMag * 0.85;
        hipYOffset = rock * 0.042 - this.runBlend * 0.032;
        chestYOffset = -rock * 0.042 - this.runBlend * 0.032;
        headYOffset = -rock * 0.014 - this.runBlend * 0.045;
        waistArchDelta = -ext * flexMag * 0.65;
      }
    }
    let hipX = spineSpec.hip[0] + hipXOffset;
    let hipY = spineSpec.hip[1] + bounceHind + hipYOffset;
    let chestX = spineSpec.chest[0] + chestXOffset;
    let chestY = spineSpec.chest[1] + bounceFront + chestYOffset;
    let headX = spineSpec.head[0] + headXOffset;
    let headY = spineSpec.head[1] + bounceFront * 0.85 + headYOffset + breath * bAmp;
    let headPitch = this.lookPitch + (spineSpec.baseHeadPitch ?? 0.03) - this.runBlend * 0.04;

    const poses = this.spec.rig.poses;
    const applyPose = (name: string, blend: number) => {
      if (blend <= 0.001 || !poses?.[name]) return;
      const t = poses[name];
      const bob = t.bobFreq ? Math.sin(this.time * t.bobFreq) * (t.bobAmp ?? 0.01) : 0;
      if (t.hip) {
        hipX = lerp(hipX, t.hip[0], blend);
        hipY = lerp(hipY, t.hip[1] + breath * 0.006, blend);
      }
      if (t.chest) {
        chestX = lerp(chestX, t.chest[0], blend);
        chestY = lerp(chestY, t.chest[1] + breath * 0.006, blend);
      }
      if (t.head) {
        headX = lerp(headX, t.head[0], blend);
        headY = lerp(headY, t.head[1] + bob + breath * 0.005, blend);
      }
      if (t.headPitch !== undefined) {
        headPitch = lerp(headPitch, t.headPitch + bob * 1.4, blend);
      }
    };

    applyPose("sit", this.sitBlend);
    applyPose("nap", this.napBlend);
    applyPose("sniff", this.sniffBlend);
    applyPose("dip", this.dipBlend);
    applyPose("stretch", this.stretchBlend);
    applyPose("stalk", this.stalkBlend);

    const bend = this.spineBend;
    let hipZ = bend * (spineSpec.bendHipZ ?? -0.12);
    let waistZ = bend * (spineSpec.bendWaistZ ?? -0.04);
    let chestZ = bend * (spineSpec.bendChestZ ?? 0.09);
    let headZ = bend * (spineSpec.bendHeadZ ?? 0.26);

    const swim = this.spec.rig.swim;
    const aq = this.spec.rig.aquatic;
    const undulatePhase = this.undulatePhaseAcc;
    if (this.spec.locomotion === "swim" && swim) {
      const amp = swim.undulateAmp * (0.45 + Math.min(1.2, this.speed) * 0.6);
      hipZ += Math.sin(undulatePhase - 0.9) * amp;
      waistZ += Math.sin(undulatePhase - 0.3) * amp * 0.7;
      chestZ += Math.sin(undulatePhase + 0.3) * amp * 0.4;
      headZ += Math.sin(undulatePhase + 0.8) * amp * 0.25;
    } else if (aq && this.swimBlend > 0.01) {
      if (aq.swimPose) {
        const sp = aq.swimPose;
        if (sp.hip) {
          hipX = lerp(hipX, sp.hip[0], this.swimBlend);
          hipY = lerp(hipY, sp.hip[1], this.swimBlend);
        }
        if (sp.chest) {
          chestX = lerp(chestX, sp.chest[0], this.swimBlend);
          chestY = lerp(chestY, sp.chest[1], this.swimBlend);
        }
        if (sp.head) {
          headX = lerp(headX, sp.head[0], this.swimBlend);
          headY = lerp(headY, sp.head[1], this.swimBlend);
        }
        if (sp.headPitch !== undefined) {
          headPitch = lerp(headPitch, sp.headPitch, this.swimBlend);
        }
      }
      const amp = (aq.undulateAmp ?? 0.038) * this.swimBlend * (0.45 + Math.min(1.2, this.speed) * 0.55);
      hipZ += Math.sin(undulatePhase - 0.9) * amp;
      waistZ += Math.sin(undulatePhase - 0.3) * amp * 0.7;
      chestZ += Math.sin(undulatePhase + 0.3) * amp * 0.4;
      headZ += Math.sin(undulatePhase + 0.8) * amp * 0.25;
    }

    const waist: Vec3 = {
      x: (hipX + chestX) * 0.5,
      y:
        (hipY + chestY) * 0.5 +
        (spineSpec.waistArch ?? 0.014) +
        waistArchDelta -
        this.napBlend * 0.01 -
        this.stretchBlend * 0.015 -
        this.stalkBlend * 0.02,
      z: waistZ,
    };
    const neckT = spineSpec.neckT ?? 0.52;
    const neckMid: Vec3 = {
      x: lerp(chestX, headX, neckT),
      y: lerp(chestY, headY, neckT),
      z: lerp(chestZ, headZ, neckT),
    };

    const earTilt =
      0.06 +
      (this.ballPhase === "alert" ? 0.14 : 0) +
      this.stalkBlend * 0.12 -
      this.runBlend * 0.24 -
      this.stretchBlend * 0.2 -
      this.napBlend * 0.2 -
      (this.hopActive ? 0.16 : 0) +
      (this.petTimer > 0 ? -0.14 : 0);
    const earTwitch =
      this.earTwitchTimer < 0.14 ? Math.sin(this.earTwitchTimer * 42) * 0.18 : 0;

    const tailOff = spineSpec.tailBaseOffset ?? [-0.13, 0.07];
    const tailBase: Vec3 = {
      x: hipX + tailOff[0],
      y: hipY + tailOff[1] - this.sitBlend * 0.02 + this.stretchBlend * 0.03,
      z: hipZ - bend * 0.05,
    };

    const wagAmp = (1 - this.napBlend * 0.9) * (0.05 + this.wagBoost * 0.24 + (this.petTimer > 0 ? 0.2 : 0));
    const tailWag = Math.sin(this.tailWagPhase) * wagAmp - bend * 0.32;
    const tailSpec = this.resolveTailSpec();
    const tailPitch =
      (tailSpec?.basePitch ?? 0.06) +
      this.sniffBlend * 0.12 +
      this.stretchBlend * 0.14 -
      this.napBlend * 0.5;
    const tailCurl = lerp(1.0 + this.wagBoost * 0.04, tailSpec?.napCurl ?? 0.22, this.napBlend);
    const tailLift = clamp(
      (tailSpec?.baseLift ?? 0.85) +
        this.wagBoost * 0.22 -
        this.runBlend * 0.48 -
        this.stretchBlend * 0.28 -
        this.sitBlend * 0.72 -
        this.stalkBlend * 0.55 -
        this.napBlend * 0.8,
      0.08,
      1.12,
    );
    const tailSway = Math.sin(this.tailSwayPhase) * (1 - this.napBlend * 0.88) * 0.065;

    let frontRight: FrontLegPose | undefined;
    let frontLeft: FrontLegPose | undefined;
    let hindRight: DataAnimalPose["hindRight"];
    let hindLeft: DataAnimalPose["hindLeft"];

    const q = this.spec.rig.quadruped;
    if (this.feet && q) {
      const ch = Math.cos(this.heading);
      const sh = Math.sin(this.heading);
      const footLocal = (idx: number, isFront: boolean, zSign: 1 | -1): Vec3 => {
        const f = this.feet![idx];
        if (this.hopActive) {
          const s = suspP.stride;
          let lx = f.sockX;
          let ly = this.pawY;
          if (this.hopIsBoundStyle) {
            const lag = suspP.leadLag;
            const strikeT =
              idx === 2 ? 0 : idx === 3 ? lag * 0.5 : idx === 0 ? 0.62 : 0.62 + lag;
            const tLeg = (this.hopCycle - strikeT + 1) % 1;
            if (!isFront) {
              if (tLeg < 0.28) {
                const p = tLeg / 0.28;
                lx = f.sockX + lerp(0.22 * s, -0.22 * s, p);
              } else {
                const p = (tLeg - 0.28) / 0.72;
                if (p < 0.42) {
                  const q = p / 0.42;
                  lx = f.sockX + lerp(-0.22 * s, -0.24 * s, q);
                  ly = this.pawY + lerp(0.03, 0.1, q);
                } else {
                  const q = (p - 0.42) / 0.58;
                  const sw = q * q * (3 - 2 * q);
                  lx = f.sockX + lerp(-0.24 * s, 0.22 * s, sw);
                  ly = this.pawY + Math.sin((1 - q) * Math.PI * 0.85) * 0.11;
                }
              }
            } else {
              if (tLeg < 0.3) {
                const p = tLeg / 0.3;
                lx = f.sockX + lerp(0.24 * s, -0.08 * s, p);
              } else {
                const p = (tLeg - 0.3) / 0.7;
                const sw = p * p * (3 - 2 * p);
                lx = f.sockX + lerp(-0.08 * s, 0.24 * s, sw);
                ly = this.pawY + Math.sin(p * Math.PI) * 0.14;
              }
            }
          } else {
            const lag = clamp(suspP.leadLag, 0.06, 0.18);
            const strikeT =
              idx === 2 ? 0 : idx === 3 ? lag : idx === 1 ? 0.48 : 0.48 + lag;
            const tLeg = (this.hopCycle - strikeT + 1) % 1;
            const stanceDuty = 0.36;
            const fwdReach = 0.28 * s;
            const backPush = isFront ? -0.26 * s : -0.25 * s;
            if (tLeg < stanceDuty) {
              const p = tLeg / stanceDuty;
              lx = f.sockX + lerp(fwdReach, backPush, p);
            } else {
              const p = (tLeg - stanceDuty) / (1 - stanceDuty);
              const sw = p * p * (3 - 2 * p);
              lx = f.sockX + lerp(backPush, fwdReach, sw);
              ly =
                this.pawY +
                Math.sin(Math.pow(p, 0.85) * Math.PI) * (isFront ? 0.16 : 0.14);
            }
          }
          return { x: lx + zSign * 0.008, y: ly, z: f.sockZ };
        }
        if (this.perchPhase === "jumping_up" || this.perchPhase === "jumping_down") {
          const t = this.perchJumpT;
          const tuckX = isFront ? lerp(-0.04, 0.16, t) : lerp(0.1, -0.14, Math.sin(t * Math.PI));
          const liftY = Math.sin(t * Math.PI) * 0.1;
          return { x: f.sockX + tuckX + zSign * 0.008, y: this.pawY + liftY, z: f.sockZ };
        }

        const dwx = f.wx - this.worldX;
        const dwz = f.wz - this.worldZ;
        let lx = dwx * ch + dwz * sh;
        let lz = -dwx * sh + dwz * ch;
        let ly = f.wy;

        if (this.sitBlend > 0.001) {
          const sx = isFront ? (q.sitFrontX ?? 0.21) + zSign * 0.012 : (q.sitHindX ?? -0.03) + zSign * 0.012;
          lx = lerp(lx, sx, this.sitBlend);
          ly = lerp(ly, this.pawY, this.sitBlend);
          lz = lerp(lz, f.sockZ, this.sitBlend);
        }
        if (this.napBlend > 0.001) {
          const nx = isFront ? (q.napFrontX ?? 0.35) + zSign * 0.02 : (q.napHindX ?? -0.14);
          lx = lerp(lx, nx, this.napBlend);
          ly = lerp(ly, this.pawY + 0.01, this.napBlend);
          lz = lerp(lz, f.sockZ, this.napBlend);
        }
        if (this.stretchBlend > 0.001) {
          const stx = isFront ? (q.stretchFrontX ?? 0.51) + zSign * 0.015 : (q.stretchHindX ?? -0.34) + zSign * 0.015;
          lx = lerp(lx, stx, this.stretchBlend);
          ly = lerp(ly, this.pawY, this.stretchBlend);
          lz = lerp(lz, f.sockZ, this.stretchBlend);
        }
        if (this.jumpOffset > 0.02) {
          ly += Math.min(0.11, this.jumpOffset * 0.2);
          lx += (isFront ? 0.05 : -0.05) * Math.min(1, this.jumpOffset * 2);
        }
        return { x: lx, y: ly, z: lz };
      };

      const frTarget = footLocal(0, true, 1);
      const flTarget = footLocal(1, true, -1);
      const hrTarget = footLocal(2, false, 1);
      const hlTarget = footLocal(3, false, -1);

      const restGate = 1 - Math.max(this.sitBlend, this.napBlend, this.stretchBlend);
      const frPro = clamp((frTarget.x - (chestX + 0.07)) * 0.2, -0.032, 0.048) * restGate;
      const flPro = clamp((flTarget.x - (chestX + 0.07)) * 0.2, -0.032, 0.048) * restGate;
      const hrPro = clamp((hrTarget.x - hipX) * 0.14, -0.025, 0.03) * restGate;
      const hlPro = clamp((hlTarget.x - hipX) * 0.14, -0.025, 0.03) * restGate;

      const fOff = q.frontRootOffset;
      const hOff = q.hindRootOffset;
      const frRoot: Vec3 = { x: chestX + fOff[0] + frPro, y: chestY + fOff[1], z: chestZ + fOff[2] };
      const flRoot: Vec3 = { x: chestX + fOff[0] + flPro, y: chestY + fOff[1], z: chestZ - fOff[2] };
      const hrRoot: Vec3 = { x: hipX + hOff[0] + hrPro, y: hipY + hOff[1], z: hipZ + hOff[2] };
      const hlRoot: Vec3 = { x: hipX + hOff[0] + hlPro, y: hipY + hOff[1], z: hipZ - hOff[2] };

      const frS = solve2BoneXY(frRoot, frTarget, q.frontLengths[0], q.frontLengths[1], q.frontMinMidY ?? 0.055, this.pawY);
      const flS = solve2BoneXY(flRoot, flTarget, q.frontLengths[0], q.frontLengths[1], q.frontMinMidY ?? 0.055, this.pawY);
      frontRight = { root: frRoot, elbow: frS.mid, paw: frS.paw };
      frontLeft = { root: flRoot, elbow: flS.mid, paw: flS.paw };

      const hlParams = {
        pawY: this.pawY,
        femurStandLen: q.hindLengths.femurStand,
        femurFoldLen: q.hindLengths.femurFold,
        tibiaLen: q.hindLengths.tibia,
        metatarsalLen: q.hindLengths.metatarsal,
      };
      hindRight = solveQuadrupedHindLeg(hrRoot, hrTarget, this.sitBlend, this.napBlend, hlParams);
      hindLeft = solveQuadrupedHindLeg(hlRoot, hlTarget, this.sitBlend, this.napBlend, hlParams);
    }

    let bipedRight: BipedLegPose | undefined;
    let bipedLeft: BipedLegPose | undefined;
    let wingRight: WingPose | undefined;
    let wingLeft: WingPose | undefined;
    let rollAngle = 0;

    const bp = this.spec.rig.biped;
    if (this.spec.locomotion === "biped" && bp) {
      const walkGate = 1 - this.swimBlend;
      const movingMix = clamp(this.speed / 0.35, 0, 1) * (1 - Math.max(this.sitBlend, this.napBlend));
      const pR = Math.sin(this.gaitPhase * Math.PI * 2);
      const pL = -pR;
      const stride = bp.stepStride * 0.5 * movingMix;
      const liftR = Math.max(0, Math.cos(this.gaitPhase * Math.PI * 2)) * bp.stepLift * movingMix;
      const liftL = Math.max(0, -Math.cos(this.gaitPhase * Math.PI * 2)) * bp.stepLift * movingMix;
      rollAngle = Math.sin(this.gaitPhase * Math.PI * 2) * (bp.waddleRoll ?? 0.14) * movingMix * walkGate;

      const hipPosR: Vec3 = { x: hipX + bp.hipOffset[0], y: hipY + bp.hipOffset[1], z: hipZ + bp.stanceZ };
      const hipPosL: Vec3 = { x: hipX + bp.hipOffset[0], y: hipY + bp.hipOffset[1], z: hipZ - bp.stanceZ };
      let pawR: Vec3 = { x: hipPosR.x + pR * stride, y: this.pawY + liftR, z: bp.stanceZ };
      let pawL: Vec3 = { x: hipPosL.x + pL * stride, y: this.pawY + liftL, z: -bp.stanceZ };

      if (aq && aq.trailLegs !== false && this.swimBlend > 0.01) {
        const kick = Math.sin(this.time * 7.2) * 0.045 * clamp(this.speed, 0.25, 1.4);
        const swimPawR: Vec3 = {
          x: hipPosR.x - 0.18 + kick * 0.4,
          y: Math.max(this.pawY, hipPosR.y - 0.025 + kick),
          z: hipPosR.z * 0.85,
        };
        const swimPawL: Vec3 = {
          x: hipPosL.x - 0.18 - kick * 0.4,
          y: Math.max(this.pawY, hipPosL.y - 0.025 - kick),
          z: hipPosL.z * 0.85,
        };
        pawR = {
          x: lerp(pawR.x, swimPawR.x, this.swimBlend),
          y: lerp(pawR.y, swimPawR.y, this.swimBlend),
          z: lerp(pawR.z, swimPawR.z, this.swimBlend),
        };
        pawL = {
          x: lerp(pawL.x, swimPawL.x, this.swimBlend),
          y: lerp(pawL.y, swimPawL.y, this.swimBlend),
          z: lerp(pawL.z, swimPawL.z, this.swimBlend),
        };
      }

      bipedRight = { hip: hipPosR, paw: pawR };
      bipedLeft = { hip: hipPosL, paw: pawL };

      if (bp.wing) {
        const w = bp.wing;
        const excited = this.petTimer > 0 || this.ballPhase !== "idle" || this.stretchBlend > 0.4 || this.jumpOffset > 0.02;
        const flapFreq = w.flapFreq ?? 6.5;
        const flapAmp = (w.flapAmp ?? 0.22) * (excited ? 1.45 : 0.25 + movingMix * 0.45) * (1 - this.napBlend * 0.9);
        const walkFlap = Math.sin(this.time * flapFreq) * flapAmp;
        const strokeFreq = aq?.wingStrokeFreq ?? 6.4;
        const strokeAmp = aq?.wingStrokeAmp ?? 0.3;
        const strokeY = Math.sin(this.time * strokeFreq) * strokeAmp;
        const strokeFwd = Math.cos(this.time * strokeFreq) * 0.08;
        const tipX = lerp(chestX + w.tipOffset[0], chestX + strokeFwd, this.swimBlend);
        const tipY = lerp(chestY + w.tipOffset[1] + walkFlap, chestY + 0.02 + strokeY, this.swimBlend);
        const tipZMag = lerp(
          w.tipOffset[2] + Math.abs(walkFlap) * 0.35,
          w.rootOffset[2] + 0.2 + Math.abs(strokeY) * 0.25,
          this.swimBlend,
        );
        wingRight = {
          root: { x: chestX + w.rootOffset[0], y: chestY + w.rootOffset[1], z: chestZ + w.rootOffset[2] },
          tip: { x: tipX, y: tipY, z: chestZ + tipZMag },
          ra: w.ra,
          rb: w.rb,
        };
        wingLeft = {
          root: { x: chestX + w.rootOffset[0], y: chestY + w.rootOffset[1], z: chestZ - w.rootOffset[2] },
          tip: { x: tipX, y: tipY, z: chestZ - tipZMag },
          ra: w.ra,
          rb: w.rb,
        };
      }
    }

    const hov = this.spec.rig.hover;
    if (this.spec.locomotion === "hover" && hov?.wing) {
      const w = hov.wing;
      const [hy0] = hov.flightAltitudeRange ?? [0.16, 0.44];
      const takeoffBoost = this.wingFoldBlend < 0.4 && this.airLiftNorm < hy0 * 0.72 ? 1.28 : 1.0;
      const hoverGate = (1 - this.wingFoldBlend) * (1 - this.glideBlend * 0.78);
      const flap = Math.sin(this.time * hov.wingFlapFreq * takeoffBoost) * hov.wingFlapAmp * hoverGate;
      const tipRb = lerp(w.rb, w.ra * 0.65, this.wingFoldBlend);
      const foldTip = hov.foldedWingTip;
      const foldX = foldTip ? foldTip[0] : -0.11;
      const foldY = foldTip ? chestY + foldTip[1] : hipY - 0.01;
      const foldZ = foldTip ? foldTip[2] : w.rootOffset[2] + 0.028;
      wingRight = {
        root: { x: chestX + w.rootOffset[0], y: chestY + w.rootOffset[1], z: chestZ + w.rootOffset[2] },
        tip: {
          x: chestX + lerp(w.tipOffset[0], foldX, this.wingFoldBlend),
          y: lerp(chestY + w.tipOffset[1] + flap, foldY, this.wingFoldBlend),
          z: chestZ + lerp(w.tipOffset[2], foldZ, this.wingFoldBlend),
        },
        ra: w.ra,
        rb: tipRb,
      };
      wingLeft = {
        root: { x: chestX + w.rootOffset[0], y: chestY + w.rootOffset[1], z: chestZ - w.rootOffset[2] },
        tip: {
          x: chestX + lerp(w.tipOffset[0], foldX, this.wingFoldBlend),
          y: lerp(chestY + w.tipOffset[1] + flap, foldY, this.wingFoldBlend),
          z: chestZ - lerp(w.tipOffset[2], foldZ, this.wingFoldBlend),
        },
        ra: w.ra,
        rb: tipRb,
      };
      if (hov.perchLegs) {
        const pl = hov.perchLegs;
        const tuck = clamp(this.airLiftNorm / 0.12, 0, 1) * (1 - this.sitBlend);
        const legZ = pl.stanceZ * lerp(1, 0.85, tuck);
        const footY = lerp(this.pawY, hipY + pl.hipOffset[1] - 0.04, tuck * 0.65);
        const footX = hipX + pl.hipOffset[0] - 0.07 * tuck;
        bipedRight = {
          hip: { x: hipX + pl.hipOffset[0], y: hipY + pl.hipOffset[1], z: hipZ + pl.stanceZ },
          paw: { x: footX, y: footY, z: legZ },
        };
        bipedLeft = {
          hip: { x: hipX + pl.hipOffset[0], y: hipY + pl.hipOffset[1], z: hipZ - pl.stanceZ },
          paw: { x: footX, y: footY, z: -legZ },
        };
      }
    }

    let altitudeY = 0;
    if (this.spec.locomotion === "hover" && hov && this.airLiftNorm > 0.02) {
      altitudeY = Math.sin(this.time * hov.bobFreq) * hov.bobAmp * (1 - this.wingFoldBlend);
    }

    let eyeState: DataAnimalPose["eyeState"] = "open";
    if (this.napBlend > 0.55) eyeState = "sleep";
    else if (this.petTimer > 0.1 || this.ballPhase === "presenting" || this.stretchBlend > 0.55) {
      eyeState = "happy";
    } else if (this.blinkDuration > 0) eyeState = "blink";

    const headYaw = clamp(this.lookYaw + bend * (spineSpec.headYawScale ?? 1.15), -0.72, 0.72);

    return {
      heading: this.heading,
      spineBend: bend,
      hip: { x: hipX, y: hipY, z: hipZ },
      waist,
      chest: { x: chestX, y: chestY, z: chestZ },
      neckMid,
      head: { x: headX, y: headY, z: headZ },
      headPitch,
      headYaw,
      earTilt,
      earTwitch,
      tailBase,
      tailPitch,
      tailWag,
      tailCurl,
      tailLift,
      tailSway,
      tailCurlFloor: this.napBlend,
      undulatePhase,
      rollAngle: rollAngle + this.bankRoll,
      frontRight,
      frontLeft,
      hindRight,
      hindLeft,
      bipedRight,
      bipedLeft,
      wingRight,
      wingLeft,
      eyeState,
      tongueAmount: this.smoothTongue,
      breath,
      napBlend: this.napBlend,
      sitBlend: this.sitBlend,
      runBlend: this.runBlend,
      altitudeY,
      bodyPitch: this.bodyPitch,
    };
  }

  render(ctx: CharacterRenderContext): void {
    const { writeCell, viewport, space, lighting, style, matcher, contrast, laneDepthOffset } = ctx;
    const pose = this.computePose();
    const scalePx = this.getScalePx(viewport.cssW, viewport.cssH, space);
    const worldX = this.x * viewport.cssW;
    const groundY = this.computeBaseScreenY(scalePx, viewport.cssH, space);
    const screenLiftPx = this.computeScreenLiftPx(groundY, viewport.cssH);

    const wz = space.waterZone;
    const minSwimRow =
      this.spec.locomotion === "swim" && wz?.mode === "front"
        ? Math.max(
            Math.max(2, Math.round(space.horizonY * viewport.rows)) + 3,
            Math.min(
              viewport.rows - 5,
              Math.round(
                space.zToScreenY(Math.min(0.88, wz.shoreZ + wz.shoreWaveAmp * 1.35), viewport.rows),
              ),
            ),
          ) + 1
        : 0;
    const maskedWriteCell: CellWriter =
      minSwimRow > 0
        ? (col, row, ch, r, g, b, depth) => {
            if (row < minSwimRow) return;
            writeCell(col, row, ch, r, g, b, depth);
          }
        : writeCell;

    const vol = new DataAnimalSdfVolume(this.spec, pose, this._variant, this.collar);
    if (style === "skeleton") {
      const { segments, joints } = buildDataAnimalSkeleton(pose, vol.prep, lighting);
      renderWireframeSkeleton(
        segments,
        joints,
        {
          heading: pose.heading,
          worldX,
          groundY,
          jumpOffset: this.spec.locomotion === "swim" ? 0 : this.jumpOffset,
          altitudeY: pose.altitudeY,
          screenLiftPx,
          scalePx,
        },
        maskedWriteCell,
        viewport,
      );
      return;
    }

    const shSpec = this.spec.bounds?.shadow;
    const shadowEnabled = shSpec ? shSpec.enabled !== false : true;
    const isAquaticShadow = this.spec.locomotion === "swim" || (this.hasAquaticMode() && this.swimBlend > 0.45);
    renderSdfActorToGrid({
      volume: vol,
      style,
      worldX,
      groundY,
      jumpOffset: isAquaticShadow ? 0 : this.jumpOffset,
      altitudeY: pose.altitudeY,
      screenLiftPx,
      scalePx,
      heading: pose.heading,
      laneDepthOffset,
      lighting,
      viewport,
      matcher,
      contrast,
      writeCell: maskedWriteCell,
      shadow: shSpec
        ? {
            enabled: shadowEnabled && !isAquaticShadow,
            rxMin: shSpec.rxMin,
            rxHeadingSpan: shSpec.rxSpan,
            ryMin: shSpec.ryMin,
            ryHeadingSpan: shSpec.rySpan,
          }
        : isAquaticShadow
          ? { enabled: false }
          : undefined,
    });
  }
}
