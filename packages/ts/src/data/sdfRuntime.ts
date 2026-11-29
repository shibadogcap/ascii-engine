import { clamp, lerp, type RGB, type Vec3 } from "../core/math";
import type { FrontLegPose, HindLegPose } from "../core/quadruped";
import type { SceneLighting, ThemeId } from "../core/scene";
import {
  CAM_COS_P,
  CAM_SIN_P,
  computeSculptLighting,
  finalizeShadedColor,
  type RayHit,
  sdCapsule,
  sdEllipsoid,
  sdRoundCone,
  sdSphere,
  type SdfShadeResult,
  type SdfVolume,
  type SkeletonJoint,
  type SkeletonSegment,
  smin,
} from "../core/sdf";
import type {
  AnimalSpecV1,
  BodyPointSpec,
  FaceMaterialsSpec,
  JointName,
  MaterialSlotSpec,
  RgbTuple,
  SdfPartSpec,
  TailSpec,
} from "./types";

export interface BipedLegPose {
  hip: Vec3;
  paw: Vec3;
}

export interface WingPose {
  root: Vec3;
  tip: Vec3;
  ra: number;
  rb: number;
}

export interface DataAnimalPose {
  heading: number;
  spineBend: number;
  hip: Vec3;
  waist: Vec3;
  chest: Vec3;
  neckMid: Vec3;
  head: Vec3;
  headPitch: number;
  headYaw: number;
  earTilt: number;
  earTwitch: number;
  tailBase: Vec3;
  tailPitch: number;
  tailWag: number;
  tailCurl: number;
  tailLift: number;
  tailSway: number;
  tailCurlFloor: number;
  undulatePhase: number;
  rollAngle: number;
  frontRight?: FrontLegPose;
  frontLeft?: FrontLegPose;
  hindRight?: HindLegPose;
  hindLeft?: HindLegPose;
  bipedRight?: BipedLegPose;
  bipedLeft?: BipedLegPose;
  wingRight?: WingPose;
  wingLeft?: WingPose;
  eyeState: "open" | "blink" | "happy" | "sleep";
  tongueAmount: number;
  breath: number;
  napBlend: number;
  sitBlend: number;
  runBlend?: number;
  altitudeY: number;
  bodyPitch?: number;
}

interface ResolvedBodyPart {
  part: SdfPartSpec;
  ax: number;
  ay: number;
  az: number;
  bx: number;
  by: number;
  bz: number;
  cx: number;
  cy: number;
  cz: number;
}

interface FinSegment3D {
  ax: number;
  ay: number;
  az: number;
  bx: number;
  by: number;
  bz: number;
  ra: number;
  rb: number;
}

export interface ResolvedVariantGeometry {
  parts: SdfPartSpec[];
  tail?: TailSpec;
  face?: FaceMaterialsSpec;
}

export function resolveVariantGeometry(
  spec: AnimalSpecV1,
  variantId?: string,
): ResolvedVariantGeometry {
  const variant = variantId ? spec.variants[variantId] : undefined;
  const partOv = variant?.partOverrides;
  const extraParts = variant?.extraParts;
  let parts: SdfPartSpec[];

  if (!partOv && (!extraParts || extraParts.length === 0)) {
    parts = spec.geometry.parts;
  } else {
    parts = [];
    for (const part of spec.geometry.parts) {
      const ov = part.id && partOv ? partOv[part.id] : undefined;
      if (ov?.hidden) continue;
      if (!ov) {
        parts.push(part);
      } else {
        parts.push({
          ...part,
          ...(ov.a !== undefined ? { a: ov.a } : {}),
          ...(ov.b !== undefined ? { b: ov.b } : {}),
          ...(ov.ra !== undefined ? { ra: ov.ra } : {}),
          ...(ov.rb !== undefined ? { rb: ov.rb } : {}),
          ...(ov.r !== undefined ? { r: ov.r } : {}),
          ...(ov.center !== undefined ? { center: ov.center } : {}),
          ...(ov.radii !== undefined ? { radii: ov.radii } : {}),
          ...(ov.radius !== undefined ? { radius: ov.radius } : {}),
          ...(ov.scale !== undefined ? { scale: ov.scale } : {}),
          ...(ov.pivot !== undefined ? { pivot: ov.pivot } : {}),
          ...(ov.k !== undefined ? { k: ov.k } : {}),
        });
      }
    }
    if (extraParts) {
      for (const ep of extraParts) parts.push(ep);
    }
  }

  const tail = variant?.tailOverride
    ? ({ ...spec.geometry.tail, ...variant.tailOverride } as TailSpec)
    : spec.geometry.tail;

  const baseFace = spec.materials.face;
  const faceOv = variant?.faceOverrides;
  let face = baseFace;
  if (faceOv) {
    face = {
      ...baseFace,
      ...faceOv,
      nose: faceOv.nose ? { ...baseFace?.nose, ...faceOv.nose } : baseFace?.nose,
      eyes: faceOv.eyes
        ? {
            ...baseFace?.eyes,
            ...faceOv.eyes,
            iris:
              faceOv.eyes.iris !== undefined
                ? faceOv.eyes.iris
                : baseFace?.eyes?.iris,
          }
        : baseFace?.eyes,
      mouth: faceOv.mouth ? { ...baseFace?.mouth, ...faceOv.mouth } : baseFace?.mouth,
      brow: faceOv.brow ? { ...baseFace?.brow, ...faceOv.brow } : baseFace?.brow,
      earInner: faceOv.earInner ? { ...baseFace?.earInner, ...faceOv.earInner } : baseFace?.earInner,
    } as FaceMaterialsSpec;
  }

  return { parts, tail, face };
}

export interface PreparedDataAnimalSDF {
  spec: AnimalSpecV1;
  pose: DataAnimalPose;
  parts: SdfPartSpec[];
  tailSpec?: TailSpec;
  faceSpec?: FaceMaterialsSpec;
  cosYaw: number;
  sinYaw: number;
  cosHeadPitch: number;
  sinHeadPitch: number;
  cosHeadYaw: number;
  sinHeadYaw: number;
  cosEar: number;
  sinEar: number;
  cosRoll: number;
  sinRoll: number;
  hasRoll: boolean;
  cosPitch: number;
  sinPitch: number;
  hasPitch: boolean;
  bodyParts: ResolvedBodyPart[];
  headParts: SdfPartSpec[];
  earParts: SdfPartSpec[];
  tailPts: Float32Array;
  tailSegments: number;
  tailCx: number;
  tailCy: number;
  tailMinX: number;
  tailMaxX: number;
  tailMinY: number;
  tailMaxY: number;
  finSegs: FinSegment3D[];
  finMinX: number;
  finMaxX: number;
  finMinY: number;
  finMaxY: number;
  boundScreenX: number;
  boundScreenY: number;
  boundR: number;
  collarA: Vec3;
  collarB: Vec3;
  bellPos: Vec3;
}

function getJoint(pose: DataAnimalPose, name: JointName | undefined): Vec3 {
  switch (name) {
    case "hip":
      return pose.hip;
    case "waist":
      return pose.waist;
    case "chest":
      return pose.chest;
    case "neckMid":
      return pose.neckMid;
    case "head":
      return pose.head;
    case "tailBase":
      return pose.tailBase;
    default:
      return { x: 0, y: 0, z: 0 };
  }
}

function resolvePoint(pose: DataAnimalPose, specPt: BodyPointSpec | undefined): Vec3 {
  if (!specPt) return { x: 0, y: 0, z: 0 };
  if (Array.isArray(specPt)) {
    const t = specPt as readonly [number, number, number];
    return { x: t[0], y: t[1], z: t[2] };
  }
  const jp = specPt as { joint?: JointName; offset?: readonly [number, number, number] };
  const j = getJoint(pose, jp.joint);
  const off = jp.offset;
  return off ? { x: j.x + off[0], y: j.y + off[1], z: j.z + off[2] } : { ...j };
}

function partActive(part: SdfPartSpec, pose: DataAnimalPose): boolean {
  if (part.when === "tongue") return pose.tongueAmount > 0.1;
  if (part.when === "not_nap") return pose.napBlend < 0.88;
  return true;
}

function evalHeadOrEarPrimitive(
  part: SdfPartSpec,
  lx: number,
  ly: number,
  lz: number,
  tongueAmount: number,
): number {
  const sx = part.scale ? part.scale[0] : 1;
  const sy = part.scale ? part.scale[1] : 1;
  const sz = part.scale ? part.scale[2] : 1;
  const maxScale = Math.max(sx, sy, sz, 1);

  const px = lx * sx;
  const py = ly * sy;
  const pz = lz * sz;

  let d: number;
  if (part.shape === "round_cone" || part.shape === "capsule") {
    const a = (part.a as readonly [number, number, number]) ?? [0, 0, 0];
    const b0 = (part.b as readonly [number, number, number]) ?? [0, 0, 0];
    const dyn = part.dynamicB;
    const bx = dyn ? b0[0] + dyn[0] * tongueAmount : b0[0];
    const by = dyn ? b0[1] + dyn[1] * tongueAmount : b0[1];
    const bz = dyn ? b0[2] + dyn[2] * tongueAmount : b0[2];
    const ra = part.shape === "capsule" ? (part.r ?? part.ra ?? 0.05) : (part.ra ?? 0.05);
    const rb = part.shape === "capsule" ? (part.r ?? part.rb ?? 0.05) : (part.rb ?? 0.05);
    d = sdRoundCone(px, py, pz, a[0], a[1], a[2], bx, by, bz, ra, rb) / maxScale;
  } else if (part.shape === "sphere") {
    const c = (part.center as readonly [number, number, number]) ?? [0, 0, 0];
    d = sdSphere(px, py, pz, c[0], c[1], c[2], part.radius ?? part.r ?? 0.05) / maxScale;
  } else {
    const c = (part.center as readonly [number, number, number]) ?? [0, 0, 0];
    const rad = part.radii ?? [0.1, 0.1, 0.1];
    d = sdEllipsoid(px, py, pz, c[0], c[1], c[2], rad[0], rad[1], rad[2]) / maxScale;
  }

  if (part.carve) {
    const cv = part.carve;
    const c = cv.center;
    const dCarve =
      cv.shape === "sphere"
        ? sdSphere(lx, ly, lz, c[0], c[1], c[2], cv.radius ?? 0.03)
        : sdEllipsoid(
            lx,
            ly,
            lz,
            c[0],
            c[1],
            c[2],
            cv.radii?.[0] ?? 0.03,
            cv.radii?.[1] ?? 0.06,
            cv.radii?.[2] ?? 0.03,
          );
    d = Math.max(d, -dCarve);
  }
  return d;
}

function combineOp(d: number, dPart: number, part: SdfPartSpec): number {
  if (d > 1e5) return dPart;
  return part.op === "smin" ? smin(d, dPart, part.k ?? 0.05) : Math.min(d, dPart);
}

export function prepareDataAnimalSDF(
  spec: AnimalSpecV1,
  pose: DataAnimalPose,
  variantId?: string,
): PreparedDataAnimalSDF {
  const resolved = resolveVariantGeometry(spec, variantId);
  const cosYaw = Math.cos(pose.heading);
  const sinYaw = Math.sin(pose.heading);
  const cosHeadPitch = Math.cos(-pose.headPitch);
  const sinHeadPitch = Math.sin(-pose.headPitch);
  const cosHeadYaw = Math.cos(-pose.headYaw);
  const sinHeadYaw = Math.sin(-pose.headYaw);
  const earRot = pose.earTilt + pose.earTwitch;
  const cosEar = Math.cos(earRot);
  const sinEar = Math.sin(earRot);
  const hasRoll = Math.abs(pose.rollAngle) > 1e-4;
  const cosRoll = hasRoll ? Math.cos(-pose.rollAngle) : 1;
  const sinRoll = hasRoll ? Math.sin(-pose.rollAngle) : 0;
  const pitch = pose.bodyPitch ?? 0;
  const hasPitch = Math.abs(pitch) > 1e-4;
  const cosPitch = hasPitch ? Math.cos(pitch) : 1;
  const sinPitch = hasPitch ? Math.sin(pitch) : 0;

  const bodyParts: ResolvedBodyPart[] = [];
  const headParts: SdfPartSpec[] = [];
  const earParts: SdfPartSpec[] = [];

  for (const part of resolved.parts) {
    if (!partActive(part, pose)) continue;
    if (part.space === "body") {
      const a = resolvePoint(pose, part.a);
      const b = resolvePoint(pose, part.b);
      const c = resolvePoint(pose, part.center);
      bodyParts.push({
        part,
        ax: a.x,
        ay: a.y,
        az: a.z,
        bx: b.x,
        by: b.y,
        bz: b.z,
        cx: c.x,
        cy: c.y,
        cz: c.z,
      });
    } else if (part.space === "head") {
      headParts.push(part);
    } else {
      earParts.push(part);
    }
  }

  // Tail geometry precompute
  const tailSpec = resolved.tail;
  const tailKind = tailSpec?.kind ?? "none";
  const tailSegments = Math.max(1, Math.min(16, tailSpec?.segments ?? 7));
  const tailPts = new Float32Array((tailSegments + 1) * 4);
  let tailCx = pose.tailBase.x;
  let tailCy = pose.tailBase.y;
  let tailMinX = 1e6;
  let tailMaxX = -1e6;
  let tailMinY = 1e6;
  let tailMaxY = -1e6;

  const finSegs: FinSegment3D[] = [];
  let finMinX = 1e6;
  let finMaxX = -1e6;
  let finMinY = 1e6;
  let finMaxY = -1e6;

  const rStart = tailSpec?.radiusStart ?? 0.055;
  const rEnd = tailSpec?.radiusEnd ?? 0.022;

  if (tailKind === "curled") {
    const curl = pose.tailCurl;
    const rx = (tailSpec?.curlRadiusX ?? 0.16) * curl;
    const ry = (tailSpec?.curlRadiusY ?? 0.16) * curl;
    tailCx = pose.tailBase.x + (tailSpec?.centerOffsetX ?? -0.05);
    tailCy = pose.tailBase.y + (tailSpec?.centerOffsetY ?? 0.19) * curl;
    const startAng = tailSpec?.startAngle ?? -Math.PI * 0.42;
    const sweepAng = tailSpec?.sweepAngle ?? Math.PI * 1.56;
    const shrinkRate = tailSpec?.shrinkRate ?? 0.28;
    const wagZBias = tailSpec?.wagZBias ?? 0.04;
    const wagZAmp = tailSpec?.wagZAmp ?? 0.2;
    const cosTP = Math.cos(pose.tailPitch);
    const sinTP = Math.sin(pose.tailPitch);

    for (let i = 0; i <= tailSegments; i++) {
      const t = i / tailSegments;
      const ang = startAng - t * sweepAng;
      const shrink = 1 - t * shrinkRate;
      const lx = Math.cos(ang) * rx * shrink;
      const ly = Math.sin(ang) * ry * shrink;
      const rxp = lx * cosTP - ly * sinTP;
      const ryp = lx * sinTP + ly * cosTP;
      const lz = (wagZBias + pose.tailWag * wagZAmp) * t;
      const rad = lerp(rStart, rEnd, t);
      const x = tailCx + rxp;
      const y = tailCy + ryp;
      const b = i * 4;
      tailPts[b] = x;
      tailPts[b + 1] = y;
      tailPts[b + 2] = pose.tailBase.z + lz;
      tailPts[b + 3] = rad;
      if (x - rad < tailMinX) tailMinX = x - rad;
      if (x + rad > tailMaxX) tailMaxX = x + rad;
      if (y - rad < tailMinY) tailMinY = y - rad;
      if (y + rad > tailMaxY) tailMaxY = y + rad;
    }
    tailMinX -= 0.06;
    tailMaxX += 0.06;
    tailMinY -= 0.06;
    tailMaxY += 0.06;
  } else if (tailKind === "s_curve") {
    const lift = pose.tailLift;
    const floorCurl = tailSpec?.napFloorCurl === false ? 0 : pose.tailCurlFloor;
    const sitWrap = (pose.sitBlend ?? 0) * (1 - floorCurl);
    const stream = pose.runBlend ?? 0;
    const sBack = lerp(0.24, 0.38, stream);
    const sWave = lerp(0.085, 0.045, stream);
    for (let i = 0; i <= tailSegments; i++) {
      const t = i / tailSegments;
      const standX = pose.tailBase.x - t * sBack + Math.sin(t * Math.PI * 1.45) * sWave;
      const standY =
        pose.tailBase.y +
        t * (0.38 * lift) +
        Math.sin(t * Math.PI * 0.85) * 0.055 * lift -
        (1 - lift) * t * 0.16;
      const standZ =
        pose.tailBase.z +
        Math.sin(t * Math.PI * 1.3 + 0.4) * pose.tailSway * t -
        pose.spineBend * 0.14 * t;

      const sitX =
        pose.tailBase.x - Math.sin(t * Math.PI * 0.88) * 0.14 + Math.pow(t, 1.45) * 0.12;
      const sitY = lerp(pose.tailBase.y, 0.068, Math.pow(t, 0.65));
      const sitZ =
        pose.tailBase.z +
        Math.sin(t * Math.PI * 0.78) * 0.19 +
        t * 0.04 +
        Math.sin(t * Math.PI) * pose.tailSway * 0.45;

      const napX =
        pose.tailBase.x - Math.sin(t * Math.PI * 0.65) * 0.09 + Math.pow(t, 1.25) * 0.34;
      const napY = lerp(pose.tailBase.y, 0.068, Math.pow(t, 0.55));
      const napZ =
        pose.tailBase.z + Math.sin(t * Math.PI * 0.82) * 0.21 + Math.pow(t, 1.4) * 0.05;

      const x = lerp(lerp(standX, sitX, sitWrap), napX, floorCurl);
      const y = Math.max(0.045, lerp(lerp(standY, sitY, sitWrap), napY, floorCurl));
      const z = lerp(lerp(standZ, sitZ, sitWrap), napZ, floorCurl);
      const rad = lerp(rStart, rEnd, t);
      const b = i * 4;
      tailPts[b] = x;
      tailPts[b + 1] = y;
      tailPts[b + 2] = z;
      tailPts[b + 3] = rad;
      if (x - rad < tailMinX) tailMinX = x - rad;
      if (x + rad > tailMaxX) tailMaxX = x + rad;
      if (y - rad < tailMinY) tailMinY = y - rad;
      if (y + rad > tailMaxY) tailMaxY = y + rad;
    }
    tailMinX -= 0.08;
    tailMaxX += 0.08;
    tailMinY -= 0.08;
    tailMaxY += 0.08;
  } else if (tailKind === "fan_fin") {
    const rays = Math.max(2, Math.min(6, tailSpec?.fanRays ?? 4));
    const len = tailSpec?.length ?? 0.34;
    const spreadY = tailSpec?.spreadY ?? 0.24;
    const swayAmp = tailSpec?.swayAmp ?? 0.13;
    const archH = tailSpec?.archHeight ?? 0.04;
    for (let r = 0; r < rays; r++) {
      const f = rays === 1 ? 0 : (r / (rays - 1)) * 2 - 1;
      const rayEndY = pose.tailBase.y + f * spreadY + (1 - Math.abs(f)) * archH;
      const rayMidY = lerp(pose.tailBase.y, rayEndY, 0.52);
      const swayMid = Math.sin(pose.undulatePhase - 1.1) * swayAmp * 0.45;
      const swayTip = Math.sin(pose.undulatePhase - 2.0) * swayAmp;
      const ax = pose.tailBase.x;
      const ay = pose.tailBase.y;
      const az = pose.tailBase.z;
      const mx = ax - len * 0.48;
      const mz = az + swayMid;
      const bx = ax - len * (0.9 + (1 - Math.abs(f)) * 0.14);
      const bz = az + swayTip;
      finSegs.push(
        { ax, ay, az, bx: mx, by: rayMidY, bz: mz, ra: rStart, rb: lerp(rStart, rEnd, 0.5) },
        { ax: mx, ay: rayMidY, az: mz, bx, by: rayEndY, bz, ra: lerp(rStart, rEnd, 0.5), rb: rEnd },
      );
    }
  } else if (tailKind === "plume" || tailKind === "stub") {
    const len = tailSpec?.length ?? (tailKind === "stub" ? 0.11 : 0.28);
    const arch = tailSpec?.archHeight ?? (tailKind === "stub" ? -0.02 : 0.16);
    const swayAmp = tailSpec?.swayAmp ?? 0.06;
    const canFloorCurl =
      tailKind === "plume" &&
      (tailSpec?.napFloorCurl ?? spec.locomotion === "quadruped");
    const floorCurl = canFloorCurl ? pose.tailCurlFloor : 0;
    const sitWrap = canFloorCurl ? (pose.sitBlend ?? 0) * (1 - floorCurl) : 0;
    const stream = pose.runBlend ?? 0;
    for (let i = 0; i <= tailSegments; i++) {
      const t = i / tailSegments;
      let x: number;
      let y: number;
      let z: number;
      if (canFloorCurl) {
        const archEff = arch * lerp(1.0, 0.22, stream);
        const lenEff = len * (1 + stream * 0.08);
        const swayGate = (1 - pose.napBlend * 0.92) * (1 - (pose.sitBlend ?? 0) * 0.65) * (1 - stream * 0.3);
        const standX = pose.tailBase.x - t * lenEff;
        const standY =
          pose.tailBase.y + t * archEff + Math.sin(t * Math.PI) * (0.045 * (1 - stream * 0.35));
        const standZ =
          pose.tailBase.z +
          Math.sin(pose.undulatePhase + t * 1.6) * swayAmp * swayGate * t +
          pose.tailWag * 0.11 * (1 - pose.napBlend * 0.9) * t -
          pose.spineBend * 0.18 * t;

        const sitX =
          pose.tailBase.x -
          Math.sin(t * Math.PI * 0.78) * (len * 0.42) +
          Math.pow(t, 1.4) * (len * 0.45);
        const sitY =
          lerp(pose.tailBase.y, 0.085, Math.pow(t, 0.6)) + Math.sin(t * Math.PI) * 0.02;
        const sitZ =
          pose.tailBase.z +
          Math.sin(t * Math.PI * 0.8) * (len * 0.48) +
          t * 0.05 +
          Math.sin(pose.undulatePhase + t * 1.4) * swayAmp * 0.25 * t;

        const napX =
          pose.tailBase.x -
          Math.sin(t * Math.PI * 0.62) * (len * 0.26) +
          Math.pow(t, 1.2) * (len * 0.82);
        const napY = lerp(pose.tailBase.y, 0.082, Math.pow(t, 0.55));
        const napZ =
          pose.tailBase.z +
          Math.sin(t * Math.PI * 0.82) * (len * 0.54) +
          Math.pow(t, 1.35) * 0.05;

        x = lerp(lerp(standX, sitX, sitWrap), napX, floorCurl);
        y = Math.max(0.055, lerp(lerp(standY, sitY, sitWrap), napY, floorCurl));
        z = lerp(lerp(standZ, sitZ, sitWrap), napZ, floorCurl);
      } else {
        x = pose.tailBase.x - t * len;
        y = pose.tailBase.y + t * arch + Math.sin(t * Math.PI) * (tailKind === "plume" ? 0.04 : 0);
        z = pose.tailBase.z + Math.sin(pose.undulatePhase + t * 1.6) * swayAmp * t + pose.tailWag * 0.12 * t;
      }
      const rad =
        tailKind === "plume" && rEnd > rStart
          ? rStart + (rEnd - rStart) * Math.sin(Math.pow(t, 0.72) * Math.PI * 0.84)
          : lerp(rStart, rEnd, t);
      const b = i * 4;
      tailPts[b] = x;
      tailPts[b + 1] = y;
      tailPts[b + 2] = z;
      tailPts[b + 3] = rad;
      if (x - rad < tailMinX) tailMinX = x - rad;
      if (x + rad > tailMaxX) tailMaxX = x + rad;
      if (y - rad < tailMinY) tailMinY = y - rad;
      if (y + rad > tailMaxY) tailMaxY = y + rad;
    }
    tailMinX -= 0.06;
    tailMaxX += 0.06;
    tailMinY -= 0.06;
    tailMaxY += 0.06;
  }

  // Swim / hover / biped fins & wings appended into finSegs for unified SDF + AABB pruning
  if (spec.locomotion === "swim" && spec.rig.swim?.fins) {
    for (const fin of spec.rig.swim.fins) {
      const j = getJoint(pose, fin.attach);
      const wave = fin.waveAmp ? Math.sin(pose.undulatePhase + 0.5) * fin.waveAmp : 0;
      const signs = fin.mirrorZ ? [1, -1] : [1];
      for (const sgn of signs) {
        finSegs.push({
          ax: j.x + fin.a[0],
          ay: j.y + fin.a[1],
          az: j.z + fin.a[2] * sgn,
          bx: j.x + fin.b[0],
          by: j.y + fin.b[1],
          bz: j.z + (fin.b[2] + wave) * sgn,
          ra: fin.ra,
          rb: fin.rb,
        });
      }
    }
  }
  for (const w of [pose.wingRight, pose.wingLeft]) {
    if (w) {
      finSegs.push({
        ax: w.root.x,
        ay: w.root.y,
        az: w.root.z,
        bx: w.tip.x,
        by: w.tip.y,
        bz: w.tip.z,
        ra: w.ra,
        rb: w.rb,
      });
    }
  }

  for (const seg of finSegs) {
    const mr = Math.max(seg.ra, seg.rb) + 0.08;
    finMinX = Math.min(finMinX, seg.ax - mr, seg.bx - mr);
    finMaxX = Math.max(finMaxX, seg.ax + mr, seg.bx + mr);
    finMinY = Math.min(finMinY, seg.ay - mr, seg.by - mr);
    finMaxY = Math.max(finMaxY, seg.ay + mr, seg.by + mr);
  }

  // Collar & bell geometry
  const collarSpec = spec.accessories?.collar;
  const ndx = pose.head.x - pose.chest.x;
  const ndy = pose.head.y - pose.chest.y;
  const ndz = pose.head.z - pose.chest.z;
  const nLen = Math.hypot(ndx, ndy, ndz) || 1;
  const ux = ndx / nLen;
  const uy = ndy / nLen;
  const uz = ndz / nLen;
  const hw = collarSpec?.halfWidth ?? 0.032;
  const bellOff = collarSpec?.bellOffset ?? 0.135;

  const collarA: Vec3 = {
    x: pose.neckMid.x - ux * hw,
    y: pose.neckMid.y - uy * hw,
    z: pose.neckMid.z - uz * hw,
  };
  const collarB: Vec3 = {
    x: pose.neckMid.x + ux * hw,
    y: pose.neckMid.y + uy * hw,
    z: pose.neckMid.z + uz * hw,
  };
  const bellPos: Vec3 = {
    x: pose.neckMid.x + uy * bellOff,
    y: pose.neckMid.y - ux * bellOff,
    z: pose.neckMid.z,
  };

  const midX = (pose.hip.x + pose.head.x) * 0.5;
  const midY = (spec.bounds?.midY ?? 0.46) - pose.napBlend * (spec.bounds?.napMidYDrop ?? 0.16);
  const midZ = pose.waist.z;
  const worldMidX = midX * cosYaw - midZ * sinYaw;
  const worldMidZ = midX * sinYaw + midZ * cosYaw;

  return {
    spec,
    pose,
    parts: resolved.parts,
    tailSpec: resolved.tail,
    faceSpec: resolved.face,
    cosYaw,
    sinYaw,
    cosHeadPitch,
    sinHeadPitch,
    cosHeadYaw,
    sinHeadYaw,
    cosEar,
    sinEar,
    cosRoll,
    sinRoll,
    hasRoll,
    cosPitch,
    sinPitch,
    hasPitch,
    bodyParts,
    headParts,
    earParts,
    tailPts,
    tailSegments,
    tailCx,
    tailCy,
    tailMinX,
    tailMaxX,
    tailMinY,
    tailMaxY,
    finSegs,
    finMinX,
    finMaxX,
    finMinY,
    finMaxY,
    boundScreenX: worldMidX,
    boundScreenY: midY * CAM_COS_P - worldMidZ * CAM_SIN_P,
    boundR: spec.bounds?.boundRadius ?? 0.96,
    collarA,
    collarB,
    bellPos,
  };
}

export function evalDataAnimalSDF(
  s: PreparedDataAnimalSDF,
  px0: number,
  py0: number,
  pz0: number,
): number {
  const p = s.pose;
  let px = px0;
  let py = py0;
  let pz = pz0;

  if (s.hasRoll) {
    const cy = py0 - 0.3;
    py = 0.3 + cy * s.cosRoll - pz0 * s.sinRoll;
    pz = cy * s.sinRoll + pz0 * s.cosRoll;
  }
  if (s.hasPitch) {
    const cy = py - 0.35;
    const rx = px * s.cosPitch + cy * s.sinPitch;
    const ry = -px * s.sinPitch + cy * s.cosPitch;
    px = rx;
    py = 0.35 + ry;
  }

  let d = 1e6;

  // 1. Body parts
  for (let i = 0; i < s.bodyParts.length; i++) {
    const bp = s.bodyParts[i];
    const part = bp.part;
    const zEval = part.mirrorZ ? Math.abs(pz) : pz;
    let dp: number;
    if (part.shape === "round_cone" || part.shape === "capsule") {
      const ra = part.shape === "capsule" ? (part.r ?? part.ra ?? 0.08) : (part.ra ?? 0.08);
      const rb = part.shape === "capsule" ? (part.r ?? part.rb ?? 0.08) : (part.rb ?? 0.08);
      dp = sdRoundCone(px, py, zEval, bp.ax, bp.ay, bp.az, bp.bx, bp.by, bp.bz, ra, rb);
    } else if (part.shape === "sphere") {
      dp = sdSphere(px, py, zEval, bp.cx, bp.cy, bp.cz, part.radius ?? part.r ?? 0.08);
    } else {
      const rad = part.radii ?? [0.12, 0.12, 0.12];
      dp = sdEllipsoid(px, py, zEval, bp.cx, bp.cy, bp.cz, rad[0], rad[1], rad[2]);
    }
    d = combineOp(d, dp, part);
  }

  // 2. Sculpted head + ears
  const hx0 = px - p.head.x;
  const hy0 = py - p.head.y;
  const hz0 = pz - p.head.z;
  const headR2 = s.spec.geometry.headBoundR2 ?? 0.34;
  if (hx0 * hx0 + hy0 * hy0 + hz0 * hz0 < headR2) {
    const hx1 = hx0 * s.cosHeadYaw - hz0 * s.sinHeadYaw;
    const hz = hx0 * s.sinHeadYaw + hz0 * s.cosHeadYaw;
    const hx = hx1 * s.cosHeadPitch - hy0 * s.sinHeadPitch;
    const hy = hx1 * s.sinHeadPitch + hy0 * s.cosHeadPitch;
    const az = Math.abs(hz);

    let dHead = 1e6;
    for (let i = 0; i < s.headParts.length; i++) {
      const hp = s.headParts[i];
      const dp = evalHeadOrEarPrimitive(hp, hx, hy, hp.mirrorZ ? az : hz, p.tongueAmount);
      dHead = combineOp(dHead, dp, hp);
    }
    for (let i = 0; i < s.earParts.length; i++) {
      const ep = s.earParts[i];
      const piv = ep.pivot ?? [0, 0.1, 0.1];
      const ex0 = hx - piv[0];
      const ey0 = hy - piv[1];
      const ez0 = (ep.mirrorZ ? az : hz) - piv[2];
      const ex = ex0 * s.cosEar - ey0 * s.sinEar;
      const ey = ex0 * s.sinEar + ey0 * s.cosEar;
      const dp = evalHeadOrEarPrimitive(ep, ex, ey, ez0, p.tongueAmount);
      dHead = combineOp(dHead, dp, ep);
    }
    if (dHead < 1e5) {
      d = d > 1e5 ? dHead : smin(d, dHead, s.spec.geometry.headBlendK ?? 0.055);
    }
  }

  // 3. Collar & bell
  const collar = s.spec.accessories?.collar;
  if (collar) {
    const nx0 = px - p.neckMid.x;
    const ny0 = py - p.neckMid.y;
    if (nx0 * nx0 + ny0 * ny0 < (collar.maxBoundDist2 ?? 0.09)) {
      const cr = collar.radius ?? 0.132;
      const br = collar.bellRadius ?? 0.032;
      const dCollar = sdRoundCone(
        px,
        py,
        pz,
        s.collarA.x,
        s.collarA.y,
        s.collarA.z,
        s.collarB.x,
        s.collarB.y,
        s.collarB.z,
        cr,
        cr,
      );
      const dBell = Math.hypot(px - s.bellPos.x, py - s.bellPos.y, pz - s.bellPos.z) - br;
      d = Math.min(d, Math.min(dCollar, dBell));
    }
  }

  // 4. Tail chain
  const tailSpec = s.tailSpec;
  const tailKind = tailSpec?.kind ?? "none";
  if (tailKind === "curled") {
    const tx0 = px - s.tailCx;
    const ty0 = py - s.tailCy;
    if (tx0 * tx0 + ty0 * ty0 < (tailSpec?.boundR2 ?? 0.16)) {
      let dTail = 1e6;
      const tp = s.tailPts;
      for (let i = 0; i < s.tailSegments; i++) {
        const a = i * 4;
        const b = a + 4;
        const seg = sdRoundCone(
          px,
          py,
          pz,
          tp[a],
          tp[a + 1],
          tp[a + 2],
          tp[b],
          tp[b + 1],
          tp[b + 2],
          tp[a + 3],
          tp[b + 3],
        );
        if (seg < dTail) dTail = seg;
      }
      d = smin(d, dTail, tailSpec?.blendK ?? 0.045);
    }
  } else if (tailKind === "s_curve" || tailKind === "plume" || tailKind === "stub") {
    if (px >= s.tailMinX && px <= s.tailMaxX && py >= s.tailMinY && py <= s.tailMaxY) {
      let dTail = 1e6;
      const tp = s.tailPts;
      for (let i = 0; i < s.tailSegments; i++) {
        const a = i * 4;
        const b = a + 4;
        const seg = sdRoundCone(
          px,
          py,
          pz,
          tp[a],
          tp[a + 1],
          tp[a + 2],
          tp[b],
          tp[b + 1],
          tp[b + 2],
          tp[a + 3],
          tp[b + 3],
        );
        if (seg < dTail) dTail = seg;
      }
      d = smin(d, dTail, tailSpec?.blendK ?? 0.036);
    }
  }

  // 5. Fan fins / swim fins / wings
  if (s.finSegs.length > 0 && px >= s.finMinX && px <= s.finMaxX && py >= s.finMinY && py <= s.finMaxY) {
    let dFin = 1e6;
    for (let i = 0; i < s.finSegs.length; i++) {
      const f = s.finSegs[i];
      const seg = sdRoundCone(px, py, pz, f.ax, f.ay, f.az, f.bx, f.by, f.bz, f.ra, f.rb);
      if (seg < dFin) dFin = seg;
    }
    d = smin(d, dFin, tailSpec?.blendK ?? 0.032);
  }

  // 6. Locomotion legs
  const quad = s.spec.rig.quadruped;
  if (
    quad &&
    p.frontRight &&
    p.frontLeft &&
    p.hindRight &&
    p.hindLeft &&
    py < p.chest.y + 0.12 &&
    !(quad.legRadii.hideOnNap && p.napBlend >= 0.88)
  ) {
    const lr = quad.legRadii;
    const fr = p.frontRight;
    const fl = p.frontLeft;
    const hr = p.hindRight;
    const hl = p.hindLeft;
    const pawOff = lr.pawForwardOffset;
    let dLegs = 1e6;

    if (px > p.waist.x - 0.12) {
      for (const leg of [fr, fl]) {
        dLegs = Math.min(
          dLegs,
          sdRoundCone(px, py, pz, leg.root.x, leg.root.y, leg.root.z, leg.elbow.x, leg.elbow.y, leg.elbow.z, lr.frontUpper[0], lr.frontUpper[1]),
          sdRoundCone(px, py, pz, leg.elbow.x, leg.elbow.y, leg.elbow.z, leg.paw.x, leg.paw.y, leg.paw.z, lr.frontLower[0], lr.frontLower[1]),
          sdEllipsoid(px, py, pz, leg.paw.x + pawOff, leg.paw.y, leg.paw.z, lr.paw[0], lr.paw[1], lr.paw[2]),
        );
      }
    }
    if (px < p.chest.x + 0.08) {
      for (const leg of [hr, hl]) {
        dLegs = Math.min(
          dLegs,
          sdRoundCone(px, py, pz, leg.root.x, leg.root.y, leg.root.z, leg.stifle.x, leg.stifle.y, leg.stifle.z, lr.hindUpper[0], lr.hindUpper[1]),
          sdRoundCone(px, py, pz, leg.stifle.x, leg.stifle.y, leg.stifle.z, leg.hock.x, leg.hock.y, leg.hock.z, lr.hindMid[0], lr.hindMid[1]),
          sdRoundCone(px, py, pz, leg.hock.x, leg.hock.y, leg.hock.z, leg.paw.x, leg.paw.y, leg.paw.z, lr.hindLower[0], lr.hindLower[1]),
          sdEllipsoid(px, py, pz, leg.paw.x + pawOff, leg.paw.y, leg.paw.z, lr.paw[0], lr.paw[1], lr.paw[2]),
        );
      }
    }
    if (dLegs < 1e5) d = smin(d, dLegs, lr.blendK);
  }

  const biped = s.spec.rig.biped ?? (s.spec.rig.hover?.perchLegs ? {
    legRadii: s.spec.rig.hover.perchLegs.legRadii,
    foot: s.spec.rig.hover.perchLegs.foot,
    footForwardOffset: 0.025,
    blendK: 0.03,
    hideOnNap: false,
  } : undefined);
  if (
    biped &&
    p.bipedRight &&
    p.bipedLeft &&
    py < p.hip.y + 0.08 &&
    !(biped.hideOnNap && p.napBlend >= 0.88)
  ) {
    let dLegs = 1e6;
    const fOff = biped.footForwardOffset ?? 0.025;
    for (const leg of [p.bipedRight, p.bipedLeft]) {
      dLegs = Math.min(
        dLegs,
        sdRoundCone(px, py, pz, leg.hip.x, leg.hip.y, leg.hip.z, leg.paw.x, leg.paw.y, leg.paw.z, biped.legRadii[0], biped.legRadii[1]),
        sdEllipsoid(px, py, pz, leg.paw.x + fOff, leg.paw.y, leg.paw.z, biped.foot[0], biped.foot[1], biped.foot[2]),
      );
    }
    d = smin(d, dLegs, biped.blendK ?? 0.032);
  }

  return d;
}

export function classifyDataAnimalMaterial(
  s: PreparedDataAnimalSDF,
  px0: number,
  py0: number,
  pz0: number,
  variantId: string,
  hasCollar: boolean,
  slotIdx: Map<string, number>,
): number {
  const p = s.pose;
  let px = px0;
  let py = py0;
  let pz = pz0;
  if (s.hasRoll) {
    const cy = py0 - 0.3;
    py = 0.3 + cy * s.cosRoll - pz0 * s.sinRoll;
    pz = cy * s.sinRoll + pz0 * s.cosRoll;
  }
  if (s.hasPitch) {
    const cy = py - 0.35;
    const rx = px * s.cosPitch + cy * s.sinPitch;
    const ry = -px * s.sinPitch + cy * s.cosPitch;
    px = rx;
    py = 0.35 + ry;
  }

  const idxOf = (name: string | undefined, fallback = 0): number =>
    name !== undefined ? (slotIdx.get(name) ?? fallback) : fallback;

  const inkIdx = idxOf("ink", 0);

  // 1. Collar & bell
  const collar = s.spec.accessories?.collar;
  if (collar && hasCollar) {
    const br = (collar.bellRadius ?? 0.032) + 0.006;
    const dBell = Math.hypot(px - s.bellPos.x, py - s.bellPos.y, pz - s.bellPos.z) - br;
    if (dBell < 0.012) return idxOf(collar.bellMaterial ?? "bell", 0);

    const cr = (collar.radius ?? 0.132) + 0.004;
    const dCollar = sdRoundCone(
      px,
      py,
      pz,
      s.collarA.x,
      s.collarA.y,
      s.collarA.z,
      s.collarB.x,
      s.collarB.y,
      s.collarB.z,
      cr,
      cr,
    );
    if (dCollar < 0.01) return idxOf(collar.material ?? "collar", 0);
  }

  // 2. Face details in head local space
  const face = s.faceSpec;
  const hx0 = px - p.head.x;
  const hy0 = py - p.head.y;
  const hz0 = pz - p.head.z;
  const inHead = hx0 * hx0 + hy0 * hy0 + hz0 * hz0 < (s.spec.geometry.headBoundR2 ?? 0.34);
  let hx = 0;
  let hy = 0;
  let hz = 0;
  let az = 0;

  if (inHead) {
    const hx1 = hx0 * s.cosHeadYaw - hz0 * s.sinHeadYaw;
    hz = hx0 * s.sinHeadYaw + hz0 * s.cosHeadYaw;
    hx = hx1 * s.cosHeadPitch - hy0 * s.sinHeadPitch;
    hy = hx1 * s.sinHeadPitch + hy0 * s.cosHeadPitch;
    az = Math.abs(hz);

    if (face?.nose) {
      const c = face.nose.center;
      const r = face.nose.radii;
      if (sdEllipsoid(hx, hy, hz, c[0], c[1], c[2], r[0], r[1], r[2]) < 0.006) {
        return idxOf(face.nose.material, inkIdx);
      }
    }

    // Dynamic tongue material check if part with when === "tongue" exists
    if (p.tongueAmount > 0.1) {
      for (const hp of s.headParts) {
        if (hp.when !== "tongue") continue;
        if (evalHeadOrEarPrimitive(hp, hx, hy, hp.mirrorZ ? az : hz, p.tongueAmount) < 0.008) {
          return idxOf("tongue", 0);
        }
      }
    }

    if (face?.eyes) {
      const eyes = face.eyes;
      if (p.eyeState === "open") {
        if (eyes.iris) {
          const ic = eyes.iris.center;
          const ir = eyes.iris.radii;
          if (sdEllipsoid(hx, hy, az, ic[0], ic[1], ic[2], ir[0], ir[1], ir[2]) < 0.004) {
            return idxOf(eyes.iris.material, inkIdx);
          }
        }
        const ec = eyes.center;
        const er = eyes.radii;
        if (sdEllipsoid(hx, hy, az, ec[0], ec[1], ec[2], er[0], er[1], er[2]) < 0.006) {
          return idxOf(eyes.material, inkIdx);
        }
      } else if (p.eyeState === "happy" && eyes.happyArch) {
        const ha = eyes.happyArch;
        const dxE = hx - ha.x;
        const archY = ha.y - dxE * dxE * ha.curve;
        if (Math.abs(dxE) < ha.halfW && Math.abs(hy - archY) < ha.thick && az > ha.minZ) {
          return idxOf(ha.material, inkIdx);
        }
      } else if (eyes.closedLine) {
        const cl = eyes.closedLine;
        if (Math.abs(hx - cl.x) < cl.halfW && Math.abs(hy - cl.y) < cl.thick && az > cl.minZ) {
          return idxOf(cl.material, inkIdx);
        }
      }
    }

    if (face?.mouth) {
      const m = face.mouth;
      const lineY = -m.yBase + (hx - (m.xRef ?? 0)) * (m.slope ?? 0);
      if (
        hx > m.xRange[0] &&
        hx < m.xRange[1] &&
        Math.abs(hy - lineY) < m.thick &&
        az > m.zRange[0] &&
        az < m.zRange[1]
      ) {
        return idxOf(m.material, inkIdx);
      }
    }

    if (face?.brow) {
      const br = face.brow;
      const rad = br.radiusOverrides?.[variantId] ?? br.radius;
      const ySc = br.yScale ?? 0.72;
      if (sdEllipsoid(hx, hy, az, br.center[0], br.center[1], br.center[2], rad, rad * ySc, rad) < 0.006) {
        return idxOf(br.material, 0);
      }
    }

    if (face?.earInner) {
      const ei = face.earInner;
      const ex0 = hx - ei.pivot[0];
      const ey0 = hy - ei.pivot[1];
      const ez0 = az - ei.pivot[2];
      const ex = ex0 * s.cosEar - ey0 * s.sinEar;
      const ey = ex0 * s.sinEar + ey0 * s.cosEar;
      if (ey > ei.yRange[0] && ey < ei.yRange[1] && ex > ei.minX && Math.abs(ez0) < ei.maxAbsZ) {
        return idxOf(ei.material, 0);
      }
    }
  }

  // 3. Marking rules evaluated in order
  const markings = s.spec.materials.markings;
  if (markings) {
    const spineT = clamp((px - p.hip.x) / Math.max(0.05, p.chest.x - p.hip.x), 0, 1);
    const spineY = p.hip.y + (p.chest.y - p.hip.y) * spineT;

    for (let i = 0; i < markings.length; i++) {
      const rule = markings[i];
      if (rule.variants && !rule.variants.includes(variantId)) continue;

      switch (rule.kind) {
        case "head_plane": {
          if (!inHead) break;
          if (rule.minX !== undefined && hx <= rule.minX) break;
          if (rule.maxX !== undefined && hx >= rule.maxX) break;
          const cut = rule.yCut + (hx - (rule.xRef ?? 0)) * (rule.ySlope ?? 0);
          const match = rule.below === false ? hy > cut : hy < cut;
          if (match) return idxOf(rule.material, 0);
          break;
        }
        case "head_region": {
          if (!inHead) break;
          const zVal = rule.absZ ? az : hz;
          if (rule.minX !== undefined && hx <= rule.minX) break;
          if (rule.maxX !== undefined && hx >= rule.maxX) break;
          if (rule.minY !== undefined && hy <= rule.minY) break;
          if (rule.maxY !== undefined && hy >= rule.maxY) break;
          if (rule.minZ !== undefined && zVal <= rule.minZ) break;
          if (rule.maxZ !== undefined && zVal >= rule.maxZ) break;
          return idxOf(rule.material, 0);
        }
        case "paws": {
          const maxNap = rule.maxNap ?? 0.6;
          if (py < rule.maxY && p.napBlend < maxNap) return idxOf(rule.material, 0);
          break;
        }
        case "chest_front": {
          if (px > p.chest.x + rule.chestXOffset && py < p.head.y - rule.headYMargin && py > rule.minY) {
            return idxOf(rule.material, 0);
          }
          break;
        }
        case "belly": {
          if (
            px > p.hip.x + rule.hipXMargin &&
            px < p.chest.x + rule.chestXMargin &&
            py < spineY - rule.belowSpine
          ) {
            return idxOf(rule.material, 0);
          }
          break;
        }
        case "tail_outer": {
          if (px < p.hip.x + 0.04 && py > p.hip.y + 0.06 && s.tailSpec?.kind === "curled") {
            let dTailSurf = 1e6;
            const tp = s.tailPts;
            for (let k = 0; k < s.tailSegments; k++) {
              const a = k * 4;
              const b = a + 4;
              const seg = sdRoundCone(px, py, pz, tp[a], tp[a + 1], tp[a + 2], tp[b], tp[b + 1], tp[b + 2], tp[a + 3], tp[b + 3]);
              if (seg < dTailSurf) dTailSurf = seg;
            }
            const dBase = Math.hypot(px - p.tailBase.x, py - p.tailBase.y);
            if (dTailSurf < 0.02 && dBase > rule.minBaseDist) {
              const dTail = Math.hypot(px - s.tailCx, py - s.tailCy);
              if (dTail >= rule.outerRadiusScale * p.tailCurl) {
                return idxOf(rule.material, 0);
              }
              return 0;
            }
          }
          break;
        }
        case "tail_segment": {
          const tk = s.tailSpec?.kind ?? "none";
          if (
            tk !== "none" &&
            tk !== "fan_fin" &&
            s.tailSegments > 0 &&
            px >= s.tailMinX &&
            px <= s.tailMaxX &&
            py >= s.tailMinY &&
            py <= s.tailMaxY
          ) {
            let bestD = 1e6;
            let bestT = 0;
            const tp = s.tailPts;
            for (let k = 0; k < s.tailSegments; k++) {
              const a = k * 4;
              const b = a + 4;
              const ax = tp[a], ay = tp[a + 1], az = tp[a + 2];
              const bx = tp[b], by = tp[b + 1], bz = tp[b + 2];
              const abx = bx - ax, aby = by - ay, abz = bz - az;
              const ab2 = abx * abx + aby * aby + abz * abz;
              const u =
                ab2 > 1e-8
                  ? clamp(((px - ax) * abx + (py - ay) * aby + (pz - az) * abz) / ab2, 0, 1)
                  : 0;
              const dSeg = sdRoundCone(px, py, pz, ax, ay, az, bx, by, bz, tp[a + 3], tp[b + 3]);
              if (dSeg < bestD) {
                bestD = dSeg;
                bestT = (k + u) / s.tailSegments;
              }
            }
            const margin = rule.surfaceMargin ?? 0.018;
            if (bestD < margin && bestT >= (rule.minT ?? 0) && bestT <= (rule.maxT ?? 1)) {
              return idxOf(rule.material, 0);
            }
          }
          break;
        }
        case "stripe_sin": {
          if (rule.space === "head" && !inHead) break;
          const sx = rule.space === "head" ? hx : px;
          const sy = rule.space === "head" ? hy : py;
          const sz = rule.space === "head" ? (rule.absZ ? az : hz) : (rule.absZ ? Math.abs(pz) : pz);
          if (rule.minX !== undefined && sx <= rule.minX) break;
          if (rule.maxX !== undefined && sx >= rule.maxX) break;
          if (rule.minY !== undefined && sy <= rule.minY) break;
          if (rule.maxY !== undefined && sy >= rule.maxY) break;
          const val = Math.sin(
            sx * (rule.freqX ?? 0) + sy * (rule.freqY ?? 0) + sz * (rule.freqZ ?? 0) + (rule.phase ?? 0),
          );
          if (val > rule.threshold) return idxOf(rule.material, 0);
          break;
        }
        case "sphere_patch": {
          const j = getJoint(p, rule.joint);
          const cx = j.x + rule.offset[0];
          const cy = j.y + rule.offset[1];
          const cz = j.z + rule.offset[2];
          const dPat = rule.ignoreZ
            ? Math.hypot(px - cx, py - cy)
            : Math.hypot(px - cx, py - cy, pz - cz);
          if (dPat < rule.radius) return idxOf(rule.material, 0);
          break;
        }
        case "ellipsoid_region": {
          if (rule.space === "head") {
            if (!inHead) break;
            const zUse = rule.mirrorZ ? az : hz;
            if (
              sdEllipsoid(hx, hy, zUse, rule.center[0], rule.center[1], rule.center[2], rule.radii[0], rule.radii[1], rule.radii[2]) < 0
            ) {
              return idxOf(rule.material, 0);
            }
          } else {
            const j = rule.joint ? getJoint(p, rule.joint) : { x: 0, y: 0, z: 0 };
            const zUse = rule.mirrorZ ? Math.abs(pz) : pz;
            if (
              sdEllipsoid(
                px,
                py,
                zUse,
                j.x + rule.center[0],
                j.y + rule.center[1],
                j.z + rule.center[2],
                rule.radii[0],
                rule.radii[1],
                rule.radii[2],
              ) < 0
            ) {
              return idxOf(rule.material, 0);
            }
          }
          break;
        }
      }
    }
  }

  return 0;
}

function toRgb(t: RgbTuple): RGB {
  return { r: t[0], g: t[1], b: t[2] };
}

function deriveColorForTheme(day: RGB, theme: ThemeId): RGB {
  if (theme === "day" || theme === "light") return day;
  if (theme === "morning") {
    return {
      r: clamp(Math.round(day.r * 1.05 + 6), 0, 255),
      g: clamp(Math.round(day.g * 1.03 + 4), 0, 255),
      b: clamp(Math.round(day.b * 1.02 + 2), 0, 255),
    };
  }
  if (theme === "sunset") {
    return {
      r: clamp(Math.round(day.r * 1.08 + 26), 0, 255),
      g: clamp(Math.round(day.g * 0.96 + 18), 0, 255),
      b: clamp(Math.round(day.b * 0.88 + 18), 0, 255),
    };
  }
  // night: lift dark tones gently while preserving contrast under moonlight
  return {
    r: clamp(Math.round(day.r * 0.88 + 26), 0, 255),
    g: clamp(Math.round(day.g * 0.9 + 28), 0, 255),
    b: clamp(Math.round(day.b * 0.96 + 34), 0, 255),
  };
}

function buildThemeColors(
  spec: AnimalSpecV1,
  variantId: string,
  theme: ThemeId,
): Map<string, RGB> {
  const variant = spec.variants[variantId] ?? spec.variants[spec.defaultVariant];
  const dayMap = variant.palettes.day;
  const themeMap = variant.palettes[theme];
  const out = new Map<string, RGB>();

  const primaryDay = toRgb(dayMap.primary ?? [180, 120, 70]);
  const primaryTheme = themeMap?.primary ? toRgb(themeMap.primary) : deriveColorForTheme(primaryDay, theme);
  out.set("primary", primaryTheme);

  const highlightTheme = themeMap?.highlight
    ? toRgb(themeMap.highlight)
    : dayMap.highlight
      ? deriveColorForTheme(toRgb(dayMap.highlight), theme)
      : {
          r: Math.min(255, primaryTheme.r + 32),
          g: Math.min(255, primaryTheme.g + 34),
          b: Math.min(255, primaryTheme.b + 30),
        };
  out.set("highlight", highlightTheme);

  const shadowTheme = themeMap?.shadow
    ? toRgb(themeMap.shadow)
    : dayMap.shadow
      ? deriveColorForTheme(toRgb(dayMap.shadow), theme)
      : {
          r: Math.round(primaryTheme.r * 0.62),
          g: Math.round(primaryTheme.g * 0.58),
          b: Math.round(primaryTheme.b * 0.56),
        };
  out.set("shadow", shadowTheme);

  for (const [k, v] of Object.entries(dayMap)) {
    if (k === "primary" || k === "highlight" || k === "shadow") continue;
    const picked = themeMap?.[k] ? toRgb(themeMap[k]) : deriveColorForTheme(toRgb(v), theme);
    out.set(k, picked);
  }
  if (themeMap) {
    for (const [k, v] of Object.entries(themeMap)) {
      if (!out.has(k)) out.set(k, toRgb(v));
    }
  }
  return out;
}

export class DataAnimalSdfVolume implements SdfVolume {
  readonly prep: PreparedDataAnimalSDF;
  readonly cosYaw: number;
  readonly sinYaw: number;
  readonly boundScreenX: number;
  readonly boundScreenY: number;
  readonly boundR: number;
  private readonly variantId: string;
  private readonly collar: boolean;
  private readonly slots: MaterialSlotSpec[];
  private readonly slotIdx = new Map<string, number>();
  private cachedPal: Map<string, RGB> | null = null;
  private cachedFrom = "";
  private cachedTo = "";
  private cachedT = -1;

  constructor(
    spec: AnimalSpecV1,
    pose: DataAnimalPose,
    variantId: string,
    collar: boolean,
  ) {
    this.prep = prepareDataAnimalSDF(spec, pose, variantId);
    this.cosYaw = this.prep.cosYaw;
    this.sinYaw = this.prep.sinYaw;
    this.boundScreenX = this.prep.boundScreenX;
    this.boundScreenY = this.prep.boundScreenY;
    this.boundR = this.prep.boundR;
    this.variantId = variantId;
    this.collar = collar;
    this.slots = spec.materials.slots;
    for (let i = 0; i < this.slots.length; i++) {
      this.slotIdx.set(this.slots[i].name, i);
    }
  }

  evalDistance(lx: number, ly: number, lz: number): number {
    return evalDataAnimalSDF(this.prep, lx, ly, lz);
  }

  classifyMaterial(lx: number, ly: number, lz: number): number {
    return classifyDataAnimalMaterial(this.prep, lx, ly, lz, this.variantId, this.collar, this.slotIdx);
  }

  private resolvePalette(lighting: SceneLighting): Map<string, RGB> {
    const b = lighting.themeBlend;
    if (
      !this.cachedPal ||
      this.cachedFrom !== b.from ||
      this.cachedTo !== b.to ||
      this.cachedT !== b.t
    ) {
      const fromPal = buildThemeColors(this.prep.spec, this.variantId, b.from);
      if (b.t <= 0 || b.from === b.to) {
        this.cachedPal = fromPal;
      } else if (b.t >= 1) {
        this.cachedPal = buildThemeColors(this.prep.spec, this.variantId, b.to);
      } else {
        const toPal = buildThemeColors(this.prep.spec, this.variantId, b.to);
        const blended = new Map<string, RGB>();
        for (const [k, ca] of fromPal.entries()) {
          const cb = toPal.get(k) ?? ca;
          blended.set(k, {
            r: Math.round(ca.r + (cb.r - ca.r) * b.t),
            g: Math.round(ca.g + (cb.g - ca.g) * b.t),
            b: Math.round(ca.b + (cb.b - ca.b) * b.t),
          });
        }
        this.cachedPal = blended;
      }
      this.cachedFrom = b.from;
      this.cachedTo = b.to;
      this.cachedT = b.t;
    }
    return this.cachedPal;
  }

  shadeMaterial(
    mat: number,
    hit: RayHit,
    lighting: SceneLighting,
    isShadedMono: boolean,
  ): SdfShadeResult {
    const pal = this.resolvePalette(lighting);
    const slot = this.slots[mat] ?? this.slots[0];
    const sculpt = computeSculptLighting(hit, lighting);
    const isDark = lighting.isDark;
    const monoInk = lighting.monoInk;
    const inkColor = pal.get("ink") ?? { r: 24, g: 20, b: 18 };

    if (slot.isInk || slot.name === "ink") {
      return {
        weight: isDark ? 0.14 : 0.96,
        r: isShadedMono ? monoInk.r : inkColor.r,
        g: isShadedMono ? monoInk.g : inkColor.g,
        b: isShadedMono ? monoInk.b : inkColor.b,
      };
    }

    const isPrimary = slot.isPrimary ?? slot.name === "primary";
    const primaryCol = pal.get("primary") ?? { r: 180, g: 120, b: 70 };
    let baseColor: RGB;
    let tonalBias = 0;

    if (isPrimary) {
      const shCol = pal.get("shadow") ?? primaryCol;
      const hiCol = pal.get("highlight") ?? primaryCol;
      const t = clamp(sculpt.lit, 0, 1);
      const cA = t < 0.5 ? shCol : primaryCol;
      const cB = t < 0.5 ? primaryCol : hiCol;
      const f = t < 0.5 ? t * 2 : (t - 0.5) * 2;
      baseColor = {
        r: Math.round(cA.r + (cB.r - cA.r) * f),
        g: Math.round(cA.g + (cB.g - cA.g) * f),
        b: Math.round(cA.b + (cB.b - cA.b) * f),
      };
    } else {
      baseColor = pal.get(slot.name) ?? primaryCol;
      tonalBias = isDark ? (slot.tonalDark ?? 0.12) : (slot.tonalLight ?? -0.1);
    }

    return finalizeShadedColor(
      baseColor,
      tonalBias,
      sculpt,
      isPrimary,
      lighting,
      isShadedMono,
    );
  }
}

export function buildDataAnimalSkeleton(
  pose: DataAnimalPose,
  prep: PreparedDataAnimalSDF,
  lighting: SceneLighting,
): { segments: SkeletonSegment[]; joints: SkeletonJoint[] } {
  const ink = lighting.monoInk;
  const muted = lighting.monoMuted;
  const accent = lighting.monoAccent;
  const segments: SkeletonSegment[] = [];
  const joints: SkeletonJoint[] = [];

  const spine: Vec3[] = [
    pose.tailBase,
    pose.hip,
    pose.waist,
    pose.chest,
    pose.neckMid,
    pose.head,
  ];
  for (let i = 0; i < spine.length - 1; i++) {
    segments.push({ a: spine[i], b: spine[i + 1], color: ink, depth: 10 });
  }
  for (const pt of spine) joints.push({ pos: pt, glyph: "+", color: accent, depth: 6 });

  const face = prep.faceSpec;
  if (face?.nose) {
    const nc = face.nose.center;
    const cosP = Math.cos(pose.headPitch);
    const sinP = Math.sin(pose.headPitch);
    const cosHY = Math.cos(pose.headYaw);
    const sinHY = Math.sin(pose.headYaw);
    const px = nc[0] * cosP - nc[1] * sinP;
    const py = nc[0] * sinP + nc[1] * cosP;
    const nose = {
      x: pose.head.x + px * cosHY - nc[2] * sinHY,
      y: pose.head.y + py,
      z: pose.head.z + px * sinHY + nc[2] * cosHY,
    };
    segments.push({ a: pose.head, b: nose, color: ink, depth: 9 });
    joints.push({ pos: nose, glyph: "o", color: accent, depth: 5 });
  }

  const tailKind = prep.tailSpec?.kind ?? "none";
  if (tailKind === "curled" || tailKind === "s_curve" || tailKind === "plume" || tailKind === "stub") {
    for (let i = 0; i < prep.tailSegments; i++) {
      const a = i * 4;
      const b = a + 4;
      segments.push({
        a: { x: prep.tailPts[a], y: prep.tailPts[a + 1], z: prep.tailPts[a + 2] },
        b: { x: prep.tailPts[b], y: prep.tailPts[b + 1], z: prep.tailPts[b + 2] },
        color: accent,
        depth: 9,
      });
    }
  }
  for (const seg of prep.finSegs) {
    segments.push({
      a: { x: seg.ax, y: seg.ay, z: seg.az },
      b: { x: seg.bx, y: seg.by, z: seg.bz },
      color: accent,
      depth: 9,
    });
  }

  if (pose.frontLeft && pose.frontRight && pose.hindLeft && pose.hindRight) {
    segments.push({ a: pose.frontLeft.root, b: pose.frontLeft.elbow, color: muted, depth: 12 });
    segments.push({ a: pose.frontLeft.elbow, b: pose.frontLeft.paw, color: muted, depth: 12 });
    segments.push({ a: pose.hindLeft.root, b: pose.hindLeft.stifle, color: muted, depth: 12 });
    segments.push({ a: pose.hindLeft.stifle, b: pose.hindLeft.hock, color: muted, depth: 12 });
    segments.push({ a: pose.hindLeft.hock, b: pose.hindLeft.paw, color: muted, depth: 12 });

    segments.push({ a: pose.frontRight.root, b: pose.frontRight.elbow, color: ink, depth: 8 });
    segments.push({ a: pose.frontRight.elbow, b: pose.frontRight.paw, color: ink, depth: 8 });
    segments.push({ a: pose.hindRight.root, b: pose.hindRight.stifle, color: ink, depth: 8 });
    segments.push({ a: pose.hindRight.stifle, b: pose.hindRight.hock, color: ink, depth: 8 });
    segments.push({ a: pose.hindRight.hock, b: pose.hindRight.paw, color: ink, depth: 8 });

    for (const paw of [pose.frontLeft.paw, pose.frontRight.paw, pose.hindLeft.paw, pose.hindRight.paw]) {
      joints.push({ pos: paw, glyph: "o", color: accent, depth: 6 });
    }
  }
  if (pose.bipedLeft && pose.bipedRight) {
    segments.push({ a: pose.bipedLeft.hip, b: pose.bipedLeft.paw, color: muted, depth: 12 });
    segments.push({ a: pose.bipedRight.hip, b: pose.bipedRight.paw, color: ink, depth: 8 });
    joints.push({ pos: pose.bipedLeft.paw, glyph: "o", color: accent, depth: 6 });
    joints.push({ pos: pose.bipedRight.paw, glyph: "o", color: accent, depth: 6 });
  }

  return { segments, joints };
}
