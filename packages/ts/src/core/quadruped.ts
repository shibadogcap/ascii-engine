import type { ViewportMetrics } from "./grid";
import { angleDiff, clamp, lerp, smoothstep, type Vec3 } from "./math";
import type { SceneSpace } from "./scene";

export interface FrontLegPose {
  root: Vec3;
  elbow: Vec3;
  paw: Vec3;
}

export interface HindLegPose {
  root: Vec3;
  stifle: Vec3;
  hock: Vec3;
  paw: Vec3;
}

export interface FootAnchor {
  sockX: number;
  sockZ: number;
  wx: number;
  wz: number;
  wy: number;
  startX: number;
  startZ: number;
  targetX: number;
  targetZ: number;
  stepProgress: number;
  stepDuration: number;
  stepLift: number;
}

export interface QuadrupedGaitParams {
  pawY: number;
  trotThreshold: number;
  trotBlendWidth: number;
  walkSwingDuty: number;
  trotSwingDuty: number;
  minFootTravel: number;
  maxFootTravel: number;
  footTravelSpeedGain: number;
  maxReachAhead: number;
  frontReachBonus: number;
  minLift: number;
  maxLift: number;
  liftMaxSpeed: number;
  tetherRadius: number;
  mode?: "walk" | "gallop" | "bound";
  gallopThreshold?: number;
  boundCycleSec?: number;
  boundHeight?: number;
  boundPitchAmp?: number;
  boundCrouch?: number;
  boundLeadLag?: number;
  boundFlightDuty?: number;
}

export const DEFAULT_QUADRUPED_GAIT: QuadrupedGaitParams = {
  pawY: 0.035,
  trotThreshold: 0.62,
  trotBlendWidth: 0.42,
  walkSwingDuty: 0.32,
  trotSwingDuty: 0.44,
  minFootTravel: 0.3,
  maxFootTravel: 0.44,
  footTravelSpeedGain: 0.09,
  maxReachAhead: 0.23,
  frontReachBonus: 0.018,
  minLift: 0.062,
  maxLift: 0.135,
  liftMaxSpeed: 1.95,
  tetherRadius: 0.32,
  mode: "walk",
};

export interface QuadrupedHindLegParams {
  pawY?: number;
  femurStandLen?: number;
  femurFoldLen?: number;
  femurStandAngle?: number;
  femurFoldAngle?: number;
  tibiaLen?: number;
  metatarsalLen?: number;
  stifleZScale?: number;
}

export function createQuadrupedFeet(
  heading: number,
  worldX: number,
  worldZ: number,
  sockets: readonly [
    readonly [number, number],
    readonly [number, number],
    readonly [number, number],
    readonly [number, number],
  ],
  pawY = 0.035,
): [FootAnchor, FootAnchor, FootAnchor, FootAnchor] {
  const ch = Math.cos(heading);
  const sh = Math.sin(heading);
  const makeFoot = (sockX: number, sockZ: number): FootAnchor => {
    const wx = worldX + sockX * ch - sockZ * sh;
    const wz = worldZ + sockX * sh + sockZ * ch;
    return {
      sockX,
      sockZ,
      wx,
      wz,
      wy: pawY,
      startX: wx,
      startZ: wz,
      targetX: wx,
      targetZ: wz,
      stepProgress: 1,
      stepDuration: 0.26,
      stepLift: 0.06,
    };
  };
  return [
    makeFoot(sockets[0][0], sockets[0][1]),
    makeFoot(sockets[1][0], sockets[1][1]),
    makeFoot(sockets[2][0], sockets[2][1]),
    makeFoot(sockets[3][0], sockets[3][1]),
  ];
}

export function solve2BoneXY(
  root: Vec3,
  target: Vec3,
  l1: number,
  l2: number,
  minMidY = 0.055,
  minPawY = 0.032,
): { mid: Vec3; paw: Vec3 } {
  const dx = target.x - root.x;
  const dy = target.y - root.y;
  const rawDist = Math.hypot(dx, dy);
  const maxReach = Math.max(0.001, (l1 + l2) * 0.99);
  const minReach = Math.abs(l1 - l2) + 0.015;
  const dist = clamp(rawDist, minReach, maxReach);

  const baseAngle = Math.atan2(dy, dx);
  const cosA = clamp(
    (l1 * l1 + dist * dist - l2 * l2) / (2 * l1 * dist),
    -1,
    1,
  );
  const jointAngle = baseAngle - Math.acos(cosA);

  const mid: Vec3 = {
    x: root.x + Math.cos(jointAngle) * l1,
    y: Math.max(minMidY, root.y + Math.sin(jointAngle) * l1),
    z: lerp(root.z, target.z, 0.5),
  };

  const scale = rawDist > maxReach && rawDist > 1e-4 ? maxReach / rawDist : 1;
  const paw: Vec3 = {
    x: root.x + dx * scale,
    y: Math.max(minPawY, root.y + dy * scale),
    z: target.z,
  };
  return { mid, paw };
}

export function solveQuadrupedHindLeg(
  hip: Vec3,
  pawTarget: Vec3,
  sitBlend: number,
  napBlend: number,
  params: QuadrupedHindLegParams = {},
): HindLegPose {
  const pawY = params.pawY ?? 0.035;
  const fold = Math.max(sitBlend, napBlend);
  const pawRelX = pawTarget.x - hip.x;
  const lift = Math.max(0, pawTarget.y - pawY);

  const femurLen = lerp(params.femurStandLen ?? 0.195, params.femurFoldLen ?? 0.165, fold);
  const femurAngle =
    lerp(params.femurStandAngle ?? -1.24, params.femurFoldAngle ?? -0.58, fold) +
    clamp(pawRelX * 1.45 + lift * 1.5, -0.44, 0.56) * (1 - fold * 0.75);

  const stifle: Vec3 = {
    x: hip.x + Math.cos(femurAngle) * femurLen,
    y: Math.max(0.1, hip.y + Math.sin(femurAngle) * femurLen),
    z: hip.z * (params.stifleZScale ?? 1.03),
  };
  const lower = solve2BoneXY(
    stifle,
    pawTarget,
    params.tibiaLen ?? 0.185,
    params.metatarsalLen ?? 0.195,
  );
  return {
    root: hip,
    stifle,
    hock: lower.mid,
    paw: lower.paw,
  };
}

export interface QuadrupedGaitState {
  heading: number;
  speed: number;
  turnRate: number;
  worldX: number;
  worldZ: number;
  gaitPhase: number;
}

export function updateQuadrupedFeet(
  feet: [FootAnchor, FootAnchor, FootAnchor, FootAnchor],
  state: QuadrupedGaitState,
  dt: number,
  movedBL: number,
  isResting: boolean,
  params: QuadrupedGaitParams = DEFAULT_QUADRUPED_GAIT,
): void {
  const ch = Math.cos(state.heading);
  const sh = Math.sin(state.heading);

  for (let i = 0; i < 4; i++) {
    const f = feet[i];
    if (f.stepProgress < 1) {
      f.stepProgress = Math.min(1, f.stepProgress + dt / f.stepDuration);
      const t = smoothstep(f.stepProgress);
      f.wx = lerp(f.startX, f.targetX, t);
      f.wz = lerp(f.startZ, f.targetZ, t);
      const arc = Math.sin(Math.pow(f.stepProgress, 0.78) * Math.PI);
      f.wy = params.pawY + arc * f.stepLift;
      if (f.stepProgress >= 1) {
        f.wx = f.targetX;
        f.wz = f.targetZ;
        f.wy = params.pawY;
      }
    }
  }

  if (isResting) {
    for (let i = 0; i < 4; i++) {
      const f = feet[i];
      const ix = state.worldX + f.sockX * ch - f.sockZ * sh;
      const iz = state.worldZ + f.sockX * sh + f.sockZ * ch;
      f.wx = lerp(f.wx, ix, 1 - Math.exp(-5 * dt));
      f.wz = lerp(f.wz, iz, 1 - Math.exp(-5 * dt));
      f.wy = params.pawY;
      f.stepProgress = 1;
    }
    return;
  }

  const isMoving = state.speed > 0.08 || Math.abs(state.turnRate) > 0.14;
  const trotMix = clamp((state.speed - params.trotThreshold) / params.trotBlendWidth, 0, 1);
  const swingDuty = lerp(params.walkSwingDuty, params.trotSwingDuty, trotMix);
  const footTravel = clamp(
    0.28 + state.speed * params.footTravelSpeedGain,
    params.minFootTravel,
    params.maxFootTravel,
  );
  const cycleDist = footTravel / (1 - swingDuty);

  const prevPhase = state.gaitPhase;
  const stepAdvance = (movedBL + Math.abs(state.turnRate) * 0.1 * dt) / cycleDist;
  state.gaitPhase = (state.gaitPhase + stepAdvance) % 1;

  const crossed = (target: number): boolean => {
    if (stepAdvance <= 1e-5) return false;
    const t = ((target % 1) + 1) % 1;
    if (prevPhase <= state.gaitPhase) {
      return t > prevPhase && t <= state.gaitPhase;
    }
    return t > prevPhase || t <= state.gaitPhase;
  };

  const triggers = [
    (0.75 + 0.25 * trotMix) % 1,
    0.25 + 0.25 * trotMix,
    0.5,
    0.0,
  ];
  const oppositeIdx = [1, 0, 3, 2];

  const launchStep = (idx: number, settleOnly: boolean) => {
    const f = feet[idx];
    const dur = settleOnly
      ? 0.2
      : clamp((cycleDist * swingDuty) / Math.max(0.34, state.speed), 0.16, 0.32);
    const lift = settleOnly
      ? 0.036
      : lerp(params.minLift, params.maxLift, clamp(state.speed / params.liftMaxSpeed, 0, 1));

    const reachAhead = settleOnly
      ? 0
      : Math.min(params.maxReachAhead, footTravel * 0.52 + (idx < 2 ? params.frontReachBonus : 0));
    const predH = state.heading + state.turnRate * dur;
    const predCos = Math.cos(predH);
    const predSin = Math.sin(predH);
    const midH = state.heading + state.turnRate * dur * 0.5;
    const travelAtLanding = settleOnly ? 0 : state.speed * dur;
    const predBodyX = state.worldX + Math.cos(midH) * travelAtLanding;
    const predBodyZ = state.worldZ + Math.sin(midH) * travelAtLanding;

    const reachSockX = f.sockX + reachAhead;
    f.startX = f.wx;
    f.startZ = f.wz;
    f.targetX = predBodyX + reachSockX * predCos - f.sockZ * predSin;
    f.targetZ = predBodyZ + reachSockX * predSin + f.sockZ * predCos;
    f.stepProgress = 0;
    f.stepDuration = dur;
    f.stepLift = lift;
  };

  if (isMoving) {
    for (let i = 0; i < 4; i++) {
      const f = feet[i];
      if (f.stepProgress < 1) continue;
      const opp = feet[oppositeIdx[i]];
      if (opp.stepProgress < 0.62 && state.speed < 1.55) continue;

      const idealX = state.worldX + f.sockX * ch - f.sockZ * sh;
      const idealZ = state.worldZ + f.sockX * sh + f.sockZ * ch;
      const err = Math.hypot(f.wx - idealX, f.wz - idealZ);

      if (crossed(triggers[i]) || err > footTravel * 0.85) {
        launchStep(i, false);
      }
    }
  } else {
    const airborne = feet.some((f) => f.stepProgress < 1);
    if (!airborne) {
      let worstIdx = -1;
      let worstErr = 0.065;
      for (let i = 0; i < 4; i++) {
        const f = feet[i];
        const idealX = state.worldX + f.sockX * ch - f.sockZ * sh;
        const idealZ = state.worldZ + f.sockX * sh + f.sockZ * ch;
        const err = Math.hypot(f.wx - idealX, f.wz - idealZ);
        if (err > worstErr) {
          worstErr = err;
          worstIdx = i;
        }
      }
      if (worstIdx !== -1) launchStep(worstIdx, true);
    }
  }

  for (let i = 0; i < 4; i++) {
    const f = feet[i];
    const idealX = state.worldX + f.sockX * ch - f.sockZ * sh;
    const idealZ = state.worldZ + f.sockX * sh + f.sockZ * ch;
    const dx = f.wx - idealX;
    const dz = f.wz - idealZ;
    const d = Math.hypot(dx, dz);
    if (d > params.tetherRadius) {
      f.wx = idealX + (dx / d) * params.tetherRadius;
      f.wz = idealZ + (dz / d) * params.tetherRadius;
    }
  }
}

export interface BicycleSteerInput {
  desiredSpeed: number;
  desiredHeading: number;
  hasSteerGoal: boolean;
  minTurnRadius: number;
  pivotTurnFloor?: number;
  turnFirstThreshold?: number;
  restingPose?: boolean;
  contain: boolean;
  skipHorizontalContain: boolean;
  isVisitor: boolean;
  stopAtDepthZ?: number | null;
  zBounds?: readonly [number, number];
}

export interface BicycleBodyState {
  x: number;
  z: number;
  worldX: number;
  worldZ: number;
  heading: number;
  speed: number;
  turnRate: number;
  spineBend: number;
}

export function stepBicycleArc(
  body: BicycleBodyState,
  steer: BicycleSteerInput,
  dt: number,
  viewport: ViewportMetrics,
  space: SceneSpace,
  scalePx: number,
): number {
  const yardW = Math.max(1, viewport.cssW);
  const yardH = Math.max(1, viewport.cssH * Math.max(0.05, space.floorBottomY - space.horizonY));
  const zSlope = space.getZSlope(body.z);

  let desiredHeading = steer.desiredHeading;
  let desiredSpeed = steer.desiredSpeed;
  let hasSteerGoal = steer.hasSteerGoal;

  if (steer.contain && desiredSpeed > 0.05) {
    const marginX = clamp((scalePx * 0.58) / yardW, 0.09, 0.22);
    const marginZ = 0.13;
    let sx = Math.cos(desiredHeading);
    let sz = Math.sin(desiredHeading);
    let nudged = false;
    if (!steer.skipHorizontalContain) {
      if (body.x < marginX) {
        sx += (marginX - body.x) * 7;
        nudged = true;
      } else if (body.x > 1 - marginX) {
        sx -= (body.x - (1 - marginX)) * 7;
        nudged = true;
      }
    }
    const zMin = steer.zBounds ? Math.max(marginZ, steer.zBounds[0]) : marginZ;
    const zMax = steer.zBounds ? Math.min(1 - marginZ, steer.zBounds[1]) : 1 - marginZ;
    if (body.z < zMin) {
      sz += (zMin - body.z) * 6.5;
      nudged = true;
    } else if (body.z > zMax) {
      sz -= (body.z - zMax) * 6.5;
      nudged = true;
    }
    if (nudged) {
      desiredHeading = Math.atan2(sz, sx);
      hasSteerGoal = true;
    }
  }

  const headingErr = hasSteerGoal ? angleDiff(desiredHeading, body.heading) : 0;

  if (steer.turnFirstThreshold !== undefined && Math.abs(headingErr) > steer.turnFirstThreshold) {
    desiredSpeed = 0;
  }

  const minArcSpeed =
    hasSteerGoal && Math.abs(headingErr) > 0.35 && desiredSpeed > 0.05
      ? Math.max(desiredSpeed * 0.72, 0.42)
      : desiredSpeed;
  const speedAccel = minArcSpeed > body.speed ? 3.8 : 4.8;
  body.speed = lerp(body.speed, minArcSpeed, 1 - Math.exp(-speedAccel * dt));

  const maxCurvatureTurn =
    steer.pivotTurnFloor !== undefined
      ? Math.max(body.speed / steer.minTurnRadius, steer.pivotTurnFloor)
      : body.speed / steer.minTurnRadius;
  const targetTurnRate = clamp(headingErr * 2.1, -maxCurvatureTurn, maxCurvatureTurn);
  body.turnRate = lerp(body.turnRate, targetTurnRate, 1 - Math.exp(-4.8 * dt));
  body.heading += body.turnRate * dt;

  if (steer.restingPose && body.speed < 0.4 && !hasSteerGoal) {
    const backHeading = -Math.PI / 2;
    const off = angleDiff(body.heading, backHeading);
    const limit = 1.1;
    if (Math.abs(off) < limit) {
      const toward = off >= 0 ? backHeading + limit : backHeading - limit;
      body.heading += clamp(angleDiff(toward, body.heading), -2.6 * dt, 2.6 * dt);
    }
  }

  const prevX = body.x;
  const prevZ = body.z;
  const travelBL = body.speed * dt;
  const distPx = travelBL * scalePx;
  body.x += (Math.cos(body.heading) * distPx) / yardW;
  body.z += (Math.sin(body.heading) * distPx * 0.8) / (yardH * zSlope);

  if (steer.stopAtDepthZ !== null && steer.stopAtDepthZ !== undefined) {
    body.z = steer.stopAtDepthZ;
  }

  const clampZMin = steer.zBounds?.[0] ?? 0.06;
  const clampZMax = steer.zBounds?.[1] ?? 0.94;
  if (steer.contain && !steer.skipHorizontalContain) {
    const mX = clamp((scalePx * 0.34) / yardW, 0.05, 0.16);
    body.x = clamp(body.x, mX, 1 - mX);
    body.z = clamp(body.z, clampZMin, clampZMax);
  } else if (!steer.isVisitor) {
    if (body.x > 1.14) body.x = -0.14;
    if (body.x < -0.14) body.x = 1.14;
    body.z = clamp(body.z, clampZMin, clampZMax);
  } else {
    body.z = clamp(body.z, Math.max(0.08, clampZMin), Math.min(0.92, clampZMax));
  }

  const actualDx = body.x - prevX;
  const actualDz = body.z - prevZ;
  const actualDxBL =
    Math.abs(actualDx) < 0.5
      ? (actualDx * yardW) / Math.max(1, scalePx)
      : Math.cos(body.heading) * travelBL;
  const actualDzBL = (actualDz * yardH * zSlope) / Math.max(1, scalePx * 0.8);
  body.worldX += actualDxBL;
  body.worldZ += actualDzBL;

  const curvature = body.speed > 0.1 ? body.turnRate / Math.max(0.45, body.speed) : 0;
  const targetBend = clamp(curvature * 0.22, -0.32, 0.32);
  body.spineBend = lerp(body.spineBend, targetBend, 1 - Math.exp(-5.2 * dt));

  return Math.hypot(actualDxBL, actualDzBL);
}
