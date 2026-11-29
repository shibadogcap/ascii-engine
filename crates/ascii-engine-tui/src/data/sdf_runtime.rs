use std::collections::HashMap;
use std::sync::Arc;

use crate::core::math::{clamp, lerp, lerp_rgb, v3, Rgb, V3};
use crate::core::quadruped::{FrontLeg, HindLeg};
use crate::core::scene::SceneLighting;
use crate::core::sdf::{
    compute_sculpt_lighting, finalize_shaded_color, sd_ellipsoid, sd_round_cone, sd_sphere, smin,
    Hit, SdfVolume, CAM_COS, CAM_SIN,
};
use crate::data::spec::{
    AnimalSpecV1, BodyPointSpec, EyesSpec, FaceMaterialsSpec, JointName, LocomotionKind,
    MarkingRuleKind, PartOp, PartShape, PartSpace, PartWhen, SdfPartSpec, TailKind, TailSpec,
};

pub fn resolve_variant_geometry(
    spec: &AnimalSpecV1,
    variant_id: &str,
) -> (Vec<SdfPartSpec>, TailSpec, FaceMaterialsSpec) {
    let var = spec.variants.get(variant_id);
    let mut parts = Vec::with_capacity(spec.parts.len() + var.map_or(0, |v| v.extra_parts.len()));
    let part_ov = var.map(|v| &v.part_overrides);
    for p in &spec.parts {
        if let Some(ov) = part_ov.and_then(|m| m.get(&p.id)) {
            if ov.hidden {
                continue;
            }
            let mut np = p.clone();
            if let Some(v) = &ov.a { np.a = Some(v.clone()); }
            if let Some(v) = &ov.b { np.b = Some(v.clone()); }
            if let Some(v) = ov.ra { np.ra = Some(v); }
            if let Some(v) = ov.rb { np.rb = Some(v); }
            if let Some(v) = ov.r { np.r = Some(v); }
            if let Some(v) = &ov.center { np.center = Some(v.clone()); }
            if let Some(v) = ov.radii { np.radii = Some(v); }
            if let Some(v) = ov.radius { np.radius = Some(v); }
            if let Some(v) = ov.scale { np.scale = Some(v); }
            if let Some(v) = ov.pivot { np.pivot = Some(v); }
            if let Some(v) = ov.k { np.k = v; }
            parts.push(np);
        } else {
            parts.push(p.clone());
        }
    }
    if let Some(v) = var {
        for ep in &v.extra_parts {
            parts.push(ep.clone());
        }
    }

    let mut tail = spec.tail.clone();
    if let Some(to) = var.and_then(|v| v.tail_override.as_ref()) {
        if let Some(v) = to.kind { tail.kind = v; }
        if let Some(v) = to.segments { tail.segments = v; }
        if let Some(v) = to.radius_start { tail.radius_start = v; }
        if let Some(v) = to.radius_end { tail.radius_end = v; }
        if let Some(v) = to.blend_k { tail.blend_k = v; }
        if let Some(v) = to.base_pitch { tail.base_pitch = v; }
        if let Some(v) = to.base_lift { tail.base_lift = v; }
        if let Some(v) = to.nap_floor_curl { tail.nap_floor_curl = Some(v); }
        if let Some(v) = to.nap_curl { tail.nap_curl = v; }
        if let Some(v) = to.length { tail.length = Some(v); }
        if let Some(v) = to.sway_amp { tail.sway_amp = v; }
    }

    let mut face = spec.face.clone();
    if let Some(fv) = var.and_then(|v| v.face_overrides.as_ref()) {
        if let Some(n) = &fv.nose { face.nose = Some(n.clone()); }
        if let Some(ev) = &fv.eyes {
            let prev = face.eyes.clone();
            face.eyes = Some(EyesSpec {
                material: ev.material.clone(),
                center: ev.center,
                radii: ev.radii,
                iris: ev.iris.clone().or_else(|| prev.as_ref().and_then(|p| p.iris.clone())),
                happy_arch: ev.happy_arch.clone().or_else(|| prev.as_ref().and_then(|p| p.happy_arch.clone())),
                closed_line: ev.closed_line.clone().or_else(|| prev.as_ref().and_then(|p| p.closed_line.clone())),
            });
        }
        if let Some(m) = &fv.mouth { face.mouth = Some(m.clone()); }
        if let Some(b) = &fv.brow { face.brow = Some(b.clone()); }
        if let Some(ei) = &fv.ear_inner { face.ear_inner = Some(ei.clone()); }
    }

    (parts, tail, face)
}

#[derive(Clone, Copy, Debug)]
pub struct BipedLegPose {
    pub hip: V3,
    pub paw: V3,
}

#[derive(Clone, Copy, Debug)]
pub struct WingPose {
    pub root: V3,
    pub tip: V3,
    pub ra: f64,
    pub rb: f64,
}

#[derive(Clone)]
pub struct DataAnimalPose {
    pub heading: f64,
    pub spine_bend: f64,
    pub hip: V3,
    pub waist: V3,
    pub chest: V3,
    pub neck_mid: V3,
    pub head: V3,
    pub head_pitch: f64,
    pub head_yaw: f64,
    pub ear_tilt: f64,
    pub ear_twitch: f64,
    pub tail_base: V3,
    pub tail_pitch: f64,
    pub tail_wag: f64,
    pub tail_curl: f64,
    pub tail_lift: f64,
    pub tail_sway: f64,
    pub tail_curl_floor: f64,
    pub undulate_phase: f64,
    pub roll_angle: f64,
    pub front_right: Option<FrontLeg>,
    pub front_left: Option<FrontLeg>,
    pub hind_right: Option<HindLeg>,
    pub hind_left: Option<HindLeg>,
    pub biped_right: Option<BipedLegPose>,
    pub biped_left: Option<BipedLegPose>,
    pub wing_right: Option<WingPose>,
    pub wing_left: Option<WingPose>,
    pub is_happy_eye: bool,
    pub is_closed_eye: bool,
    pub tongue_amount: f64,
    pub nap_blend: f64,
    pub sit_blend: f64,
    pub run_blend: f64,
    pub altitude_y: f64,
    pub body_pitch: f64,
}

struct ResolvedBodyPart {
    part_idx: usize,
    ax: f64,
    ay: f64,
    az: f64,
    bx: f64,
    by: f64,
    bz: f64,
    cx: f64,
    cy: f64,
    cz: f64,
}

struct FinSeg {
    ax: f64,
    ay: f64,
    az: f64,
    bx: f64,
    by: f64,
    bz: f64,
    ra: f64,
    rb: f64,
}

#[inline]
fn get_joint(pose: &DataAnimalPose, name: Option<JointName>) -> V3 {
    match name {
        Some(JointName::Hip) => pose.hip,
        Some(JointName::Waist) => pose.waist,
        Some(JointName::Chest) => pose.chest,
        Some(JointName::NeckMid) => pose.neck_mid,
        Some(JointName::Head) => pose.head,
        Some(JointName::TailBase) => pose.tail_base,
        None => V3::default(),
    }
}

fn resolve_point(pose: &DataAnimalPose, pt: Option<&BodyPointSpec>) -> V3 {
    match pt {
        None => V3::default(),
        Some(BodyPointSpec::Fixed(t)) => v3(t[0], t[1], t[2]),
        Some(BodyPointSpec::JointRef { joint, offset }) => {
            let j = get_joint(pose, *joint);
            match offset {
                Some(off) => v3(j.x + off[0], j.y + off[1], j.z + off[2]),
                None => j,
            }
        }
    }
}

fn part_active(part: &SdfPartSpec, pose: &DataAnimalPose) -> bool {
    match part.when {
        PartWhen::Always => true,
        PartWhen::Tongue => pose.tongue_amount > 0.1,
        PartWhen::NotNap => pose.nap_blend < 0.88,
    }
}

#[inline]
fn combine_op(d: f64, dp: f64, part: &SdfPartSpec) -> f64 {
    if d > 1e5 {
        return dp;
    }
    match part.op {
        PartOp::Smin => smin(d, dp, part.k),
        PartOp::Union => d.min(dp),
    }
}

fn eval_head_or_ear_primitive(
    part: &SdfPartSpec,
    lx: f64,
    ly: f64,
    lz: f64,
    tongue: f64,
) -> f64 {
    let [sx, sy, sz] = part.scale.unwrap_or([1.0, 1.0, 1.0]);
    let max_scale = sx.max(sy).max(sz).max(1.0);
    let p = v3(lx * sx, ly * sy, lz * sz);

    let mut d = match part.shape {
        PartShape::RoundCone | PartShape::Capsule => {
            let a = match &part.a {
                Some(BodyPointSpec::Fixed(t)) => v3(t[0], t[1], t[2]),
                _ => V3::default(),
            };
            let b0 = match &part.b {
                Some(BodyPointSpec::Fixed(t)) => v3(t[0], t[1], t[2]),
                _ => V3::default(),
            };
            let b = match part.dynamic_b {
                Some(dyn_b) => v3(
                    b0.x + dyn_b[0] * tongue,
                    b0.y + dyn_b[1] * tongue,
                    b0.z + dyn_b[2] * tongue,
                ),
                None => b0,
            };
            let (ra, rb) = if part.shape == PartShape::Capsule {
                let r = part.r.or(part.ra).unwrap_or(0.05);
                (r, r)
            } else {
                (part.ra.unwrap_or(0.05), part.rb.unwrap_or(0.05))
            };
            sd_round_cone(p, a, b, ra, rb) / max_scale
        }
        PartShape::Sphere => {
            let c = match &part.center {
                Some(BodyPointSpec::Fixed(t)) => v3(t[0], t[1], t[2]),
                _ => V3::default(),
            };
            sd_sphere(p, c, part.radius.or(part.r).unwrap_or(0.05)) / max_scale
        }
        PartShape::Ellipsoid => {
            let c = match &part.center {
                Some(BodyPointSpec::Fixed(t)) => v3(t[0], t[1], t[2]),
                _ => V3::default(),
            };
            let [rx, ry, rz] = part.radii.unwrap_or([0.1, 0.1, 0.1]);
            sd_ellipsoid(p, c, rx, ry, rz) / max_scale
        }
    };

    if let Some(cv) = &part.carve {
        let cp = v3(lx, ly, lz);
        let c = v3(cv.center[0], cv.center[1], cv.center[2]);
        let d_carve = if cv.is_sphere {
            sd_sphere(cp, c, cv.radius)
        } else {
            sd_ellipsoid(cp, c, cv.radii[0], cv.radii[1], cv.radii[2])
        };
        d = d.max(-d_carve);
    }
    d
}

fn derive_color(day: Rgb, theme: &str) -> Rgb {
    match theme {
        "morning" => (
            (day.0 as f64 * 1.05 + 6.0).round().clamp(0.0, 255.0) as u8,
            (day.1 as f64 * 1.03 + 4.0).round().clamp(0.0, 255.0) as u8,
            (day.2 as f64 * 1.02 + 2.0).round().clamp(0.0, 255.0) as u8,
        ),
        "sunset" => (
            (day.0 as f64 * 1.08 + 26.0).round().clamp(0.0, 255.0) as u8,
            (day.1 as f64 * 0.96 + 18.0).round().clamp(0.0, 255.0) as u8,
            (day.2 as f64 * 0.88 + 18.0).round().clamp(0.0, 255.0) as u8,
        ),
        "night" => (
            (day.0 as f64 * 0.88 + 26.0).round().clamp(0.0, 255.0) as u8,
            (day.1 as f64 * 0.9 + 28.0).round().clamp(0.0, 255.0) as u8,
            (day.2 as f64 * 0.96 + 34.0).round().clamp(0.0, 255.0) as u8,
        ),
        _ => day,
    }
}

struct ThemeSlotColors {
    by_slot: Vec<Rgb>,
    primary: Rgb,
    highlight: Rgb,
    shadow: Rgb,
    ink: Rgb,
}

fn build_theme_slot_colors(
    spec: &AnimalSpecV1,
    variant_id: &str,
    theme: &str,
) -> ThemeSlotColors {
    let variant = spec
        .variants
        .get(variant_id)
        .or_else(|| spec.variants.get(&spec.default_variant))
        .expect("variant exists");
    let day_map = variant.palettes.get("day").expect("day palette exists");
    let theme_map = variant.palettes.get(theme);

    let pick = |key: &str| -> Option<Rgb> {
        if let Some(tm) = theme_map {
            if let Some(&c) = tm.get(key) {
                return Some(c);
            }
        }
        day_map.get(key).map(|&c| derive_color(c, theme))
    };

    let primary = pick("primary").unwrap_or((180, 120, 70));
    let highlight = pick("highlight").unwrap_or((
        primary.0.saturating_add(32),
        primary.1.saturating_add(34),
        primary.2.saturating_add(30),
    ));
    let shadow = pick("shadow").unwrap_or((
        (primary.0 as f64 * 0.62).round() as u8,
        (primary.1 as f64 * 0.58).round() as u8,
        (primary.2 as f64 * 0.56).round() as u8,
    ));
    let ink = pick("ink").unwrap_or((24, 20, 18));

    let by_slot = spec
        .slots
        .iter()
        .map(|slot| match slot.name.as_str() {
            "primary" => primary,
            "highlight" => highlight,
            "shadow" => shadow,
            other => pick(other).unwrap_or(primary),
        })
        .collect();

    ThemeSlotColors {
        by_slot,
        primary,
        highlight,
        shadow,
        ink,
    }
}

pub struct DataAnimalSdfVolume {
    spec: Arc<AnimalSpecV1>,
    pose: DataAnimalPose,
    parts: Vec<SdfPartSpec>,
    tail_spec: TailSpec,
    face_spec: FaceMaterialsSpec,
    variant_id: String,
    collar: bool,
    cos_yaw: f64,
    sin_yaw: f64,
    cos_head_pitch: f64,
    sin_head_pitch: f64,
    cos_head_yaw: f64,
    sin_head_yaw: f64,
    cos_ear: f64,
    sin_ear: f64,
    cos_roll: f64,
    sin_roll: f64,
    has_roll: bool,
    cos_pitch: f64,
    sin_pitch: f64,
    has_pitch: bool,
    body_parts: Vec<ResolvedBodyPart>,
    head_part_indices: Vec<usize>,
    ear_part_indices: Vec<usize>,
    tail_pts: Vec<[f64; 4]>,
    tail_segments: usize,
    tail_cx: f64,
    tail_cy: f64,
    tail_min_x: f64,
    tail_max_x: f64,
    tail_min_y: f64,
    tail_max_y: f64,
    fin_segs: Vec<FinSeg>,
    fin_min_x: f64,
    fin_max_x: f64,
    fin_min_y: f64,
    fin_max_y: f64,
    bound_screen_x: f64,
    bound_screen_y: f64,
    bound_r: f64,
    collar_a: V3,
    collar_b: V3,
    bell_pos: V3,
    slot_idx: HashMap<String, u8>,
    ink_idx: u8,
    // 0: morning, 1: day, 2: sunset, 3: night, 4: light
    themes: [ThemeSlotColors; 5],
}

impl DataAnimalSdfVolume {
    pub fn prepare(
        spec: Arc<AnimalSpecV1>,
        pose: DataAnimalPose,
        variant_id: &str,
        collar: bool,
    ) -> Self {
        let (parts, tail_spec, face_spec) = resolve_variant_geometry(&spec, variant_id);
        let cos_yaw = pose.heading.cos();
        let sin_yaw = pose.heading.sin();
        let cos_head_pitch = (-pose.head_pitch).cos();
        let sin_head_pitch = (-pose.head_pitch).sin();
        let cos_head_yaw = (-pose.head_yaw).cos();
        let sin_head_yaw = (-pose.head_yaw).sin();
        let ear_rot = pose.ear_tilt + pose.ear_twitch;
        let cos_ear = ear_rot.cos();
        let sin_ear = ear_rot.sin();
        let has_roll = pose.roll_angle.abs() > 1e-4;
        let cos_roll = if has_roll { (-pose.roll_angle).cos() } else { 1.0 };
        let sin_roll = if has_roll { (-pose.roll_angle).sin() } else { 0.0 };
        let has_pitch = pose.body_pitch.abs() > 1e-4;
        let cos_pitch = if has_pitch { pose.body_pitch.cos() } else { 1.0 };
        let sin_pitch = if has_pitch { pose.body_pitch.sin() } else { 0.0 };

        let mut body_parts = Vec::new();
        let mut head_part_indices = Vec::new();
        let mut ear_part_indices = Vec::new();

        for (i, part) in parts.iter().enumerate() {
            if !part_active(part, &pose) {
                continue;
            }
            match part.space {
                PartSpace::Body => {
                    let a = resolve_point(&pose, part.a.as_ref());
                    let b = resolve_point(&pose, part.b.as_ref());
                    let c = resolve_point(&pose, part.center.as_ref());
                    body_parts.push(ResolvedBodyPart {
                        part_idx: i,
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
                }
                PartSpace::Head => head_part_indices.push(i),
                PartSpace::Ear => ear_part_indices.push(i),
            }
        }

        let tail_spec_ref = &tail_spec;
        let tail_segments = tail_spec_ref.segments.clamp(1, 16);
        let mut tail_pts = vec![[0.0; 4]; tail_segments + 1];
        let mut tail_cx = pose.tail_base.x;
        let mut tail_cy = pose.tail_base.y;
        let mut tail_min_x = 1e6_f64;
        let mut tail_max_x = -1e6_f64;
        let mut tail_min_y = 1e6_f64;
        let mut tail_max_y = -1e6_f64;
        let mut fin_segs = Vec::new();
        let mut fin_min_x = 1e6_f64;
        let mut fin_max_x = -1e6_f64;
        let mut fin_min_y = 1e6_f64;
        let mut fin_max_y = -1e6_f64;

        let r_start = tail_spec.radius_start;
        let r_end = tail_spec.radius_end;

        match tail_spec.kind {
            TailKind::Curled => {
                let curl = pose.tail_curl;
                let rx = tail_spec.curl_radius_x * curl;
                let ry = tail_spec.curl_radius_y * curl;
                tail_cx = pose.tail_base.x + tail_spec.center_offset_x;
                tail_cy = pose.tail_base.y + tail_spec.center_offset_y * curl;
                let cos_tp = pose.tail_pitch.cos();
                let sin_tp = pose.tail_pitch.sin();
                for i in 0..=tail_segments {
                    let t = i as f64 / tail_segments as f64;
                    let ang = tail_spec.start_angle - t * tail_spec.sweep_angle;
                    let shrink = 1.0 - t * tail_spec.shrink_rate;
                    let lx = ang.cos() * rx * shrink;
                    let ly = ang.sin() * ry * shrink;
                    let rxp = lx * cos_tp - ly * sin_tp;
                    let ryp = lx * sin_tp + ly * cos_tp;
                    let lz = (tail_spec.wag_z_bias + pose.tail_wag * tail_spec.wag_z_amp) * t;
                    let rad = lerp(r_start, r_end, t);
                    let x = tail_cx + rxp;
                    let y = tail_cy + ryp;
                    tail_pts[i] = [x, y, pose.tail_base.z + lz, rad];
                    tail_min_x = tail_min_x.min(x - rad);
                    tail_max_x = tail_max_x.max(x + rad);
                    tail_min_y = tail_min_y.min(y - rad);
                    tail_max_y = tail_max_y.max(y + rad);
                }
                tail_min_x -= 0.06;
                tail_max_x += 0.06;
                tail_min_y -= 0.06;
                tail_max_y += 0.06;
            }
            TailKind::SCurve => {
                let lift = pose.tail_lift;
                let fc = if tail_spec.nap_floor_curl == Some(false) {
                    0.0
                } else {
                    pose.tail_curl_floor
                };
                let sit_wrap = pose.sit_blend * (1.0 - fc);
                let stream = pose.run_blend;
                let s_back = lerp(0.24, 0.38, stream);
                let s_wave = lerp(0.085, 0.045, stream);
                for i in 0..=tail_segments {
                    let t = i as f64 / tail_segments as f64;
                    let sx = pose.tail_base.x - t * s_back + (t * std::f64::consts::PI * 1.45).sin() * s_wave;
                    let sy = pose.tail_base.y
                        + t * (0.38 * lift)
                        + (t * std::f64::consts::PI * 0.85).sin() * 0.055 * lift
                        - (1.0 - lift) * t * 0.16;
                    let sz = pose.tail_base.z
                        + (t * std::f64::consts::PI * 1.3 + 0.4).sin() * pose.tail_sway * t
                        - pose.spine_bend * 0.14 * t;

                    let sit_x = pose.tail_base.x - (t * std::f64::consts::PI * 0.88).sin() * 0.14
                        + t.powf(1.45) * 0.12;
                    let sit_y = lerp(pose.tail_base.y, 0.068, t.powf(0.65));
                    let sit_z = pose.tail_base.z
                        + (t * std::f64::consts::PI * 0.78).sin() * 0.19
                        + t * 0.04
                        + (t * std::f64::consts::PI).sin() * pose.tail_sway * 0.45;

                    let nx = pose.tail_base.x - (t * std::f64::consts::PI * 0.65).sin() * 0.09
                        + t.powf(1.25) * 0.34;
                    let ny = lerp(pose.tail_base.y, 0.068, t.powf(0.55));
                    let nz = pose.tail_base.z
                        + (t * std::f64::consts::PI * 0.82).sin() * 0.21
                        + t.powf(1.4) * 0.05;

                    let x = lerp(lerp(sx, sit_x, sit_wrap), nx, fc);
                    let y = lerp(lerp(sy, sit_y, sit_wrap), ny, fc).max(0.045);
                    let z = lerp(lerp(sz, sit_z, sit_wrap), nz, fc);
                    let rad = lerp(r_start, r_end, t);
                    tail_pts[i] = [x, y, z, rad];
                    tail_min_x = tail_min_x.min(x - rad);
                    tail_max_x = tail_max_x.max(x + rad);
                    tail_min_y = tail_min_y.min(y - rad);
                    tail_max_y = tail_max_y.max(y + rad);
                }
                tail_min_x -= 0.08;
                tail_max_x += 0.08;
                tail_min_y -= 0.08;
                tail_max_y += 0.08;
            }
            TailKind::FanFin => {
                let rays = tail_spec.fan_rays.clamp(2, 6);
                let len = tail_spec.length.unwrap_or(0.34);
                let spread_y = tail_spec.spread_y;
                let arch_h = tail_spec.arch_height.unwrap_or(0.04);
                let sway_amp = tail_spec.sway_amp;
                for r in 0..rays {
                    let f = if rays == 1 {
                        0.0
                    } else {
                        (r as f64 / (rays - 1) as f64) * 2.0 - 1.0
                    };
                    let ray_end_y = pose.tail_base.y + f * spread_y + (1.0 - f.abs()) * arch_h;
                    let ray_mid_y = lerp(pose.tail_base.y, ray_end_y, 0.52);
                    let sway_mid = (pose.undulate_phase - 1.1).sin() * sway_amp * 0.45;
                    let sway_tip = (pose.undulate_phase - 2.0).sin() * sway_amp;
                    let (ax, ay, az) = (pose.tail_base.x, pose.tail_base.y, pose.tail_base.z);
                    let mx = ax - len * 0.48;
                    let mz = az + sway_mid;
                    let bx = ax - len * (0.9 + (1.0 - f.abs()) * 0.14);
                    let bz = az + sway_tip;
                    let r_mid = lerp(r_start, r_end, 0.5);
                    fin_segs.push(FinSeg {
                        ax,
                        ay,
                        az,
                        bx: mx,
                        by: ray_mid_y,
                        bz: mz,
                        ra: r_start,
                        rb: r_mid,
                    });
                    fin_segs.push(FinSeg {
                        ax: mx,
                        ay: ray_mid_y,
                        az: mz,
                        bx,
                        by: ray_end_y,
                        bz,
                        ra: r_mid,
                        rb: r_end,
                    });
                }
            }
            TailKind::Plume | TailKind::Stub => {
                let is_stub = tail_spec.kind == TailKind::Stub;
                let len = tail_spec.length.unwrap_or(if is_stub { 0.11 } else { 0.28 });
                let arch = tail_spec.arch_height.unwrap_or(if is_stub { -0.02 } else { 0.16 });
                let can_floor_curl = tail_spec.kind == TailKind::Plume
                    && tail_spec
                        .nap_floor_curl
                        .unwrap_or(spec.locomotion == LocomotionKind::Quadruped);
                let fc = if can_floor_curl { pose.tail_curl_floor } else { 0.0 };
                let sit_wrap = if can_floor_curl {
                    pose.sit_blend * (1.0 - fc)
                } else {
                    0.0
                };
                let stream = pose.run_blend;
                for i in 0..=tail_segments {
                    let t = i as f64 / tail_segments as f64;
                    let (x, y, z) = if can_floor_curl {
                        let arch_eff = arch * lerp(1.0, 0.22, stream);
                        let len_eff = len * (1.0 + stream * 0.08);
                        let sway_gate = (1.0 - pose.nap_blend * 0.92)
                            * (1.0 - pose.sit_blend * 0.65)
                            * (1.0 - stream * 0.3);
                        let sx = pose.tail_base.x - t * len_eff;
                        let sy = pose.tail_base.y
                            + t * arch_eff
                            + (t * std::f64::consts::PI).sin() * (0.045 * (1.0 - stream * 0.35));
                        let sz = pose.tail_base.z
                            + (pose.undulate_phase + t * 1.6).sin() * tail_spec.sway_amp * sway_gate * t
                            + pose.tail_wag * 0.11 * (1.0 - pose.nap_blend * 0.9) * t
                            - pose.spine_bend * 0.18 * t;

                        let sit_x = pose.tail_base.x
                            - (t * std::f64::consts::PI * 0.78).sin() * (len * 0.42)
                            + t.powf(1.4) * (len * 0.45);
                        let sit_y = lerp(pose.tail_base.y, 0.085, t.powf(0.6))
                            + (t * std::f64::consts::PI).sin() * 0.02;
                        let sit_z = pose.tail_base.z
                            + (t * std::f64::consts::PI * 0.8).sin() * (len * 0.48)
                            + t * 0.05
                            + (pose.undulate_phase + t * 1.4).sin() * tail_spec.sway_amp * 0.25 * t;

                        let nx = pose.tail_base.x
                            - (t * std::f64::consts::PI * 0.62).sin() * (len * 0.26)
                            + t.powf(1.2) * (len * 0.82);
                        let ny = lerp(pose.tail_base.y, 0.082, t.powf(0.55));
                        let nz = pose.tail_base.z
                            + (t * std::f64::consts::PI * 0.82).sin() * (len * 0.54)
                            + t.powf(1.35) * 0.05;

                        (
                            lerp(lerp(sx, sit_x, sit_wrap), nx, fc),
                            lerp(lerp(sy, sit_y, sit_wrap), ny, fc).max(0.055),
                            lerp(lerp(sz, sit_z, sit_wrap), nz, fc),
                        )
                    } else {
                        (
                            pose.tail_base.x - t * len,
                            pose.tail_base.y
                                + t * arch
                                + if is_stub { 0.0 } else { (t * std::f64::consts::PI).sin() * 0.04 },
                            pose.tail_base.z
                                + (pose.undulate_phase + t * 1.6).sin() * tail_spec.sway_amp * t
                                + pose.tail_wag * 0.12 * t,
                        )
                    };
                    let rad = if tail_spec.kind == TailKind::Plume && r_end > r_start {
                        r_start + (r_end - r_start) * (t.powf(0.72) * std::f64::consts::PI * 0.84).sin()
                    } else {
                        lerp(r_start, r_end, t)
                    };
                    tail_pts[i] = [x, y, z, rad];
                    tail_min_x = tail_min_x.min(x - rad);
                    tail_max_x = tail_max_x.max(x + rad);
                    tail_min_y = tail_min_y.min(y - rad);
                    tail_max_y = tail_max_y.max(y + rad);
                }
                tail_min_x -= 0.06;
                tail_max_x += 0.06;
                tail_min_y -= 0.06;
                tail_max_y += 0.06;
            }
            TailKind::None => {}
        }

        if spec.locomotion == LocomotionKind::Swim {
            if let Some(swim) = &spec.rig.swim {
                for fin in &swim.fins {
                    let j = get_joint(&pose, Some(fin.attach));
                    let wave = if fin.wave_amp.abs() > 1e-6 {
                        (pose.undulate_phase + 0.5).sin() * fin.wave_amp
                    } else {
                        0.0
                    };
                    let signs: &[f64] = if fin.mirror_z { &[1.0, -1.0] } else { &[1.0] };
                    for &sgn in signs {
                        fin_segs.push(FinSeg {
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
        }
        for w_opt in [pose.wing_right, pose.wing_left] {
            if let Some(w) = w_opt {
                fin_segs.push(FinSeg {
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

        for seg in &fin_segs {
            let mr = seg.ra.max(seg.rb) + 0.08;
            fin_min_x = fin_min_x.min(seg.ax - mr).min(seg.bx - mr);
            fin_max_x = fin_max_x.max(seg.ax + mr).max(seg.bx + mr);
            fin_min_y = fin_min_y.min(seg.ay - mr).min(seg.by - mr);
            fin_max_y = fin_max_y.max(seg.ay + mr).max(seg.by + mr);
        }

        let ndx = pose.head.x - pose.chest.x;
        let ndy = pose.head.y - pose.chest.y;
        let ndz = pose.head.z - pose.chest.z;
        let n_len = (ndx * ndx + ndy * ndy + ndz * ndz).sqrt().max(1e-6);
        let (ux, uy, uz) = (ndx / n_len, ndy / n_len, ndz / n_len);
        let hw = spec.collar.as_ref().map(|c| c.half_width).unwrap_or(0.032);
        let bell_off = spec.collar.as_ref().map(|c| c.bell_offset).unwrap_or(0.135);
        let collar_a = v3(
            pose.neck_mid.x - ux * hw,
            pose.neck_mid.y - uy * hw,
            pose.neck_mid.z - uz * hw,
        );
        let collar_b = v3(
            pose.neck_mid.x + ux * hw,
            pose.neck_mid.y + uy * hw,
            pose.neck_mid.z + uz * hw,
        );
        let bell_pos = v3(
            pose.neck_mid.x + uy * bell_off,
            pose.neck_mid.y - ux * bell_off,
            pose.neck_mid.z,
        );

        let mid_x = (pose.hip.x + pose.head.x) * 0.5;
        let mid_y = spec.bounds.mid_y - pose.nap_blend * spec.bounds.nap_mid_y_drop;
        let mid_z = pose.waist.z;
        let world_mid_x = mid_x * cos_yaw - mid_z * sin_yaw;
        let world_mid_z = mid_x * sin_yaw + mid_z * cos_yaw;

        let mut slot_idx = HashMap::new();
        for (i, s) in spec.slots.iter().enumerate() {
            slot_idx.insert(s.name.clone(), i as u8);
        }
        let ink_idx = *slot_idx.get("ink").unwrap_or(&0);

        let themes = [
            build_theme_slot_colors(&spec, variant_id, "morning"),
            build_theme_slot_colors(&spec, variant_id, "day"),
            build_theme_slot_colors(&spec, variant_id, "sunset"),
            build_theme_slot_colors(&spec, variant_id, "night"),
            build_theme_slot_colors(&spec, variant_id, "light"),
        ];

        Self {
            spec: Arc::clone(&spec),
            pose,
            parts,
            tail_spec,
            face_spec,
            variant_id: variant_id.to_string(),
            collar,
            cos_yaw,
            sin_yaw,
            cos_head_pitch,
            sin_head_pitch,
            cos_head_yaw,
            sin_head_yaw,
            cos_ear,
            sin_ear,
            cos_roll,
            sin_roll,
            has_roll,
            cos_pitch,
            sin_pitch,
            has_pitch,
            body_parts,
            head_part_indices,
            ear_part_indices,
            tail_pts,
            tail_segments,
            tail_cx,
            tail_cy,
            tail_min_x,
            tail_max_x,
            tail_min_y,
            tail_max_y,
            fin_segs,
            fin_min_x,
            fin_max_x,
            fin_min_y,
            fin_max_y,
            bound_screen_x: world_mid_x,
            bound_screen_y: mid_y * CAM_COS - world_mid_z * CAM_SIN,
            bound_r: spec.bounds.bound_radius,
            collar_a,
            collar_b,
            bell_pos,
            slot_idx,
            ink_idx,
            themes,
        }
    }

    #[inline]
    fn pose_adjust(&self, p0: V3) -> V3 {
        let mut p = if self.has_roll {
            let cy = p0.y - 0.3;
            v3(
                p0.x,
                0.3 + cy * self.cos_roll - p0.z * self.sin_roll,
                cy * self.sin_roll + p0.z * self.cos_roll,
            )
        } else {
            p0
        };
        if self.has_pitch {
            let cy = p.y - 0.35;
            let rx = p.x * self.cos_pitch + cy * self.sin_pitch;
            let ry = -p.x * self.sin_pitch + cy * self.cos_pitch;
            p = v3(rx, 0.35 + ry, p.z);
        }
        p
    }

    #[inline]
    fn idx_of(&self, name: &str, fallback: u8) -> u8 {
        *self.slot_idx.get(name).unwrap_or(&fallback)
    }

    fn theme_colors(&self, theme_id: &str) -> &ThemeSlotColors {
        match theme_id {
            "morning" => &self.themes[0],
            "sunset" => &self.themes[2],
            "night" => &self.themes[3],
            "light" => &self.themes[4],
            _ => &self.themes[1],
        }
    }
}

impl SdfVolume for DataAnimalSdfVolume {
    fn yaw_trig(&self) -> (f64, f64) {
        (self.cos_yaw, self.sin_yaw)
    }

    fn bound(&self) -> (f64, f64, f64) {
        (self.bound_screen_x, self.bound_screen_y, self.bound_r)
    }

    fn eval_sdf(&self, p0: V3) -> f64 {
        let p = self.pose_adjust(p0);
        let pose = &self.pose;
        let mut d = 1e6_f64;

        for bp in &self.body_parts {
            let part = &self.parts[bp.part_idx];
            let eval_p = v3(p.x, p.y, if part.mirror_z { p.z.abs() } else { p.z });
            let dp = match part.shape {
                PartShape::RoundCone | PartShape::Capsule => {
                    let (ra, rb) = if part.shape == PartShape::Capsule {
                        let r = part.r.or(part.ra).unwrap_or(0.08);
                        (r, r)
                    } else {
                        (part.ra.unwrap_or(0.08), part.rb.unwrap_or(0.08))
                    };
                    sd_round_cone(
                        eval_p,
                        v3(bp.ax, bp.ay, bp.az),
                        v3(bp.bx, bp.by, bp.bz),
                        ra,
                        rb,
                    )
                }
                PartShape::Sphere => {
                    sd_sphere(eval_p, v3(bp.cx, bp.cy, bp.cz), part.radius.or(part.r).unwrap_or(0.08))
                }
                PartShape::Ellipsoid => {
                    let [rx, ry, rz] = part.radii.unwrap_or([0.12, 0.12, 0.12]);
                    sd_ellipsoid(eval_p, v3(bp.cx, bp.cy, bp.cz), rx, ry, rz)
                }
            };
            d = combine_op(d, dp, part);
        }

        let hx0 = p.x - pose.head.x;
        let hy0 = p.y - pose.head.y;
        let hz0 = p.z - pose.head.z;
        if hx0 * hx0 + hy0 * hy0 + hz0 * hz0 < self.spec.head_bound_r2 {
            let hx1 = hx0 * self.cos_head_yaw - hz0 * self.sin_head_yaw;
            let hz = hx0 * self.sin_head_yaw + hz0 * self.cos_head_yaw;
            let hx = hx1 * self.cos_head_pitch - hy0 * self.sin_head_pitch;
            let hy = hx1 * self.sin_head_pitch + hy0 * self.cos_head_pitch;
            let az = hz.abs();

            let mut d_head = 1e6_f64;
            for &idx in &self.head_part_indices {
                let hp = &self.parts[idx];
                let dp = eval_head_or_ear_primitive(
                    hp,
                    hx,
                    hy,
                    if hp.mirror_z { az } else { hz },
                    pose.tongue_amount,
                );
                d_head = combine_op(d_head, dp, hp);
            }
            for &idx in &self.ear_part_indices {
                let ep = &self.parts[idx];
                let piv = ep.pivot.unwrap_or([0.0, 0.1, 0.1]);
                let ex0 = hx - piv[0];
                let ey0 = hy - piv[1];
                let ez0 = (if ep.mirror_z { az } else { hz }) - piv[2];
                let ex = ex0 * self.cos_ear - ey0 * self.sin_ear;
                let ey = ex0 * self.sin_ear + ey0 * self.cos_ear;
                let dp = eval_head_or_ear_primitive(ep, ex, ey, ez0, pose.tongue_amount);
                d_head = combine_op(d_head, dp, ep);
            }
            if d_head < 1e5 {
                d = if d > 1e5 {
                    d_head
                } else {
                    smin(d, d_head, self.spec.head_blend_k)
                };
            }
        }

        if let Some(collar) = &self.spec.collar {
            let nx0 = p.x - pose.neck_mid.x;
            let ny0 = p.y - pose.neck_mid.y;
            if nx0 * nx0 + ny0 * ny0 < collar.max_bound_dist2 {
                let dc = sd_round_cone(
                    p,
                    self.collar_a,
                    self.collar_b,
                    collar.radius,
                    collar.radius,
                );
                let db = sd_sphere(p, self.bell_pos, collar.bell_radius);
                d = d.min(dc.min(db));
            }
        }

        let tail = &self.tail_spec;
        match tail.kind {
            TailKind::Curled => {
                let tx0 = p.x - self.tail_cx;
                let ty0 = p.y - self.tail_cy;
                if tx0 * tx0 + ty0 * ty0 < tail.bound_r2 {
                    let mut dt = 1e6_f64;
                    for i in 0..self.tail_segments {
                        let a = self.tail_pts[i];
                        let b = self.tail_pts[i + 1];
                        dt = dt.min(sd_round_cone(
                            p,
                            v3(a[0], a[1], a[2]),
                            v3(b[0], b[1], b[2]),
                            a[3],
                            b[3],
                        ));
                    }
                    d = smin(d, dt, tail.blend_k);
                }
            }
            TailKind::SCurve | TailKind::Plume | TailKind::Stub => {
                if p.x >= self.tail_min_x
                    && p.x <= self.tail_max_x
                    && p.y >= self.tail_min_y
                    && p.y <= self.tail_max_y
                {
                    let mut dt = 1e6_f64;
                    for i in 0..self.tail_segments {
                        let a = self.tail_pts[i];
                        let b = self.tail_pts[i + 1];
                        dt = dt.min(sd_round_cone(
                            p,
                            v3(a[0], a[1], a[2]),
                            v3(b[0], b[1], b[2]),
                            a[3],
                            b[3],
                        ));
                    }
                    d = smin(d, dt, tail.blend_k);
                }
            }
            _ => {}
        }

        if !self.fin_segs.is_empty()
            && p.x >= self.fin_min_x
            && p.x <= self.fin_max_x
            && p.y >= self.fin_min_y
            && p.y <= self.fin_max_y
        {
            let mut df = 1e6_f64;
            for seg in &self.fin_segs {
                df = df.min(sd_round_cone(
                    p,
                    v3(seg.ax, seg.ay, seg.az),
                    v3(seg.bx, seg.by, seg.bz),
                    seg.ra,
                    seg.rb,
                ));
            }
            d = smin(d, df, tail.blend_k);
        }

        if let (Some(q), Some(fr), Some(fl), Some(hr), Some(hl)) = (
            &self.spec.rig.quadruped,
            &pose.front_right,
            &pose.front_left,
            &pose.hind_right,
            &pose.hind_left,
        ) {
            if p.y < pose.chest.y + 0.12 && !(q.leg_radii.hide_on_nap && pose.nap_blend >= 0.88) {
                let lr = &q.leg_radii;
                let paw_off = lr.paw_forward_offset;
                let mut dl = 1e6_f64;
                if p.x > pose.waist.x - 0.12 {
                    for leg in [fr, fl] {
                        dl = dl
                            .min(sd_round_cone(p, leg.root, leg.elbow, lr.front_upper[0], lr.front_upper[1]))
                            .min(sd_round_cone(p, leg.elbow, leg.paw, lr.front_lower[0], lr.front_lower[1]))
                            .min(sd_ellipsoid(
                                p,
                                v3(leg.paw.x + paw_off, leg.paw.y, leg.paw.z),
                                lr.paw[0],
                                lr.paw[1],
                                lr.paw[2],
                            ));
                    }
                }
                if p.x < pose.chest.x + 0.08 {
                    for leg in [hr, hl] {
                        dl = dl
                            .min(sd_round_cone(p, leg.root, leg.stifle, lr.hind_upper[0], lr.hind_upper[1]))
                            .min(sd_round_cone(p, leg.stifle, leg.hock, lr.hind_mid[0], lr.hind_mid[1]))
                            .min(sd_round_cone(p, leg.hock, leg.paw, lr.hind_lower[0], lr.hind_lower[1]))
                            .min(sd_ellipsoid(
                                p,
                                v3(leg.paw.x + paw_off, leg.paw.y, leg.paw.z),
                                lr.paw[0],
                                lr.paw[1],
                                lr.paw[2],
                            ));
                    }
                }
                if dl < 1e5 {
                    d = smin(d, dl, lr.blend_k);
                }
            }
        }

        if let (Some(br), Some(bl)) = (&pose.biped_right, &pose.biped_left) {
            let (radii, foot, foot_off, blend_k, hide_nap) = if let Some(bp) = &self.spec.rig.biped {
                (bp.leg_radii, bp.foot, bp.foot_forward_offset, bp.blend_k, bp.hide_on_nap)
            } else if let Some(pl) = self.spec.rig.hover.as_ref().and_then(|h| h.perch_legs.as_ref()) {
                (pl.leg_radii, pl.foot, 0.025, 0.03, false)
            } else {
                ([0.04, 0.028], [0.08, 0.025, 0.055], 0.03, 0.032, false)
            };
            if p.y < pose.hip.y + 0.08 && !(hide_nap && pose.nap_blend >= 0.88) {
                let mut dl = 1e6_f64;
                for leg in [br, bl] {
                    dl = dl
                        .min(sd_round_cone(p, leg.hip, leg.paw, radii[0], radii[1]))
                        .min(sd_ellipsoid(
                            p,
                            v3(leg.paw.x + foot_off, leg.paw.y, leg.paw.z),
                            foot[0],
                            foot[1],
                            foot[2],
                        ));
                }
                d = smin(d, dl, blend_k);
            }
        }

        d
    }

    fn classify(&self, p0: V3) -> u8 {
        let p = self.pose_adjust(p0);
        let pose = &self.pose;

        if self.collar {
            if let Some(c) = &self.spec.collar {
                let db = sd_sphere(p, self.bell_pos, c.bell_radius + 0.006);
                if db < 0.012 {
                    return self.idx_of(&c.bell_material, 0);
                }
                let dc = sd_round_cone(p, self.collar_a, self.collar_b, c.radius + 0.004, c.radius + 0.004);
                if dc < 0.01 {
                    return self.idx_of(&c.material, 0);
                }
            }
        }

        let hx0 = p.x - pose.head.x;
        let hy0 = p.y - pose.head.y;
        let hz0 = p.z - pose.head.z;
        let in_head = hx0 * hx0 + hy0 * hy0 + hz0 * hz0 < self.spec.head_bound_r2;
        let (mut hx, mut hy, mut hz, mut az) = (0.0, 0.0, 0.0, 0.0);

        if in_head {
            let hx1 = hx0 * self.cos_head_yaw - hz0 * self.sin_head_yaw;
            hz = hx0 * self.sin_head_yaw + hz0 * self.cos_head_yaw;
            hx = hx1 * self.cos_head_pitch - hy0 * self.sin_head_pitch;
            hy = hx1 * self.sin_head_pitch + hy0 * self.cos_head_pitch;
            az = hz.abs();
            let h_sym = v3(hx, hy, az);
            let h_pt = v3(hx, hy, hz);
            let face = &self.face_spec;

            if let Some(nose) = &face.nose {
                let c = nose.center;
                let r = nose.radii;
                if sd_ellipsoid(h_pt, v3(c[0], c[1], c[2]), r[0], r[1], r[2]) < 0.006 {
                    return self.idx_of(&nose.material, self.ink_idx);
                }
            }
            if pose.tongue_amount > 0.1 {
                for &idx in &self.head_part_indices {
                    let hp = &self.parts[idx];
                    if hp.when != PartWhen::Tongue {
                        continue;
                    }
                    if eval_head_or_ear_primitive(
                        hp,
                        hx,
                        hy,
                        if hp.mirror_z { az } else { hz },
                        pose.tongue_amount,
                    ) < 0.008
                    {
                        return self.idx_of("tongue", 0);
                    }
                }
            }
            if let Some(eyes) = &face.eyes {
                if !pose.is_closed_eye && !pose.is_happy_eye {
                    if let Some(iris) = &eyes.iris {
                        let ic = iris.center;
                        let ir = iris.radii;
                        if sd_ellipsoid(h_sym, v3(ic[0], ic[1], ic[2]), ir[0], ir[1], ir[2]) < 0.004 {
                            return self.idx_of(&iris.material, self.ink_idx);
                        }
                    }
                    let ec = eyes.center;
                    let er = eyes.radii;
                    if sd_ellipsoid(h_sym, v3(ec[0], ec[1], ec[2]), er[0], er[1], er[2]) < 0.006 {
                        return self.idx_of(&eyes.material, self.ink_idx);
                    }
                } else if pose.is_happy_eye {
                    if let Some(ha) = &eyes.happy_arch {
                        let dx_e = hx - ha.x;
                        let arch_y = ha.y - dx_e * dx_e * ha.curve;
                        if dx_e.abs() < ha.half_w && (hy - arch_y).abs() < ha.thick && az > ha.min_z {
                            let m = ha.material.as_deref().unwrap_or("ink");
                            return self.idx_of(m, self.ink_idx);
                        }
                    }
                } else if let Some(cl) = &eyes.closed_line {
                    if (hx - cl.x).abs() < cl.half_w && (hy - cl.y).abs() < cl.thick && az > cl.min_z {
                        let m = cl.material.as_deref().unwrap_or("ink");
                        return self.idx_of(m, self.ink_idx);
                    }
                }
            }
            if let Some(m) = &face.mouth {
                let line_y = -m.y_base + (hx - m.x_ref) * m.slope;
                if hx > m.x_range[0]
                    && hx < m.x_range[1]
                    && (hy - line_y).abs() < m.thick
                    && az > m.z_range[0]
                    && az < m.z_range[1]
                {
                    return self.idx_of(m.material.as_deref().unwrap_or("ink"), self.ink_idx);
                }
            }
            if let Some(br) = &face.brow {
                let rad = *br.radius_overrides.get(&self.variant_id).unwrap_or(&br.radius);
                if sd_ellipsoid(
                    h_sym,
                    v3(br.center[0], br.center[1], br.center[2]),
                    rad,
                    rad * br.y_scale,
                    rad,
                ) < 0.006
                {
                    return self.idx_of(&br.material, 0);
                }
            }
            if let Some(ei) = &face.ear_inner {
                let ex0 = hx - ei.pivot[0];
                let ey0 = hy - ei.pivot[1];
                let ez0 = az - ei.pivot[2];
                let ex = ex0 * self.cos_ear - ey0 * self.sin_ear;
                let ey = ex0 * self.sin_ear + ey0 * self.cos_ear;
                if ey > ei.y_range[0] && ey < ei.y_range[1] && ex > ei.min_x && ez0.abs() < ei.max_abs_z {
                    return self.idx_of(&ei.material, 0);
                }
            }
        }

        let spine_t = clamp(
            (p.x - pose.hip.x) / (pose.chest.x - pose.hip.x).max(0.05),
            0.0,
            1.0,
        );
        let spine_y = pose.hip.y + (pose.chest.y - pose.hip.y) * spine_t;

        for rule in &self.spec.markings {
            if let Some(vs) = &rule.variants {
                if !vs.iter().any(|v| v == &self.variant_id) {
                    continue;
                }
            }
            let mat = self.idx_of(&rule.material, 0);
            match &rule.kind {
                MarkingRuleKind::HeadPlane { min_x, max_x, y_cut, y_slope, x_ref, below } => {
                    if !in_head { continue; }
                    if min_x.is_some_and(|mx| hx <= mx) || max_x.is_some_and(|mx| hx >= mx) {
                        continue;
                    }
                    let cut = y_cut + (hx - x_ref) * y_slope;
                    let matched = if *below { hy < cut } else { hy > cut };
                    if matched { return mat; }
                }
                MarkingRuleKind::HeadRegion { min_x, max_x, min_y, max_y, min_z, max_z, abs_z } => {
                    if !in_head { continue; }
                    let zv = if *abs_z { az } else { hz };
                    if min_x.is_some_and(|v| hx <= v)
                        || max_x.is_some_and(|v| hx >= v)
                        || min_y.is_some_and(|v| hy <= v)
                        || max_y.is_some_and(|v| hy >= v)
                        || min_z.is_some_and(|v| zv <= v)
                        || max_z.is_some_and(|v| zv >= v)
                    {
                        continue;
                    }
                    return mat;
                }
                MarkingRuleKind::Paws { max_y, max_nap } => {
                    if p.y < *max_y && pose.nap_blend < *max_nap {
                        return mat;
                    }
                }
                MarkingRuleKind::ChestFront { chest_x_offset, head_y_margin, min_y } => {
                    if p.x > pose.chest.x + chest_x_offset
                        && p.y < pose.head.y - head_y_margin
                        && p.y > *min_y
                    {
                        return mat;
                    }
                }
                MarkingRuleKind::Belly { hip_x_margin, chest_x_margin, below_spine } => {
                    if p.x > pose.hip.x + hip_x_margin
                        && p.x < pose.chest.x + chest_x_margin
                        && p.y < spine_y - below_spine
                    {
                        return mat;
                    }
                }
                MarkingRuleKind::TailOuter { min_base_dist, outer_radius_scale } => {
                    if p.x < pose.hip.x + 0.04
                        && p.y > pose.hip.y + 0.06
                        && self.tail_spec.kind == TailKind::Curled
                    {
                        let mut d_surf = 1e6_f64;
                        for k in 0..self.tail_segments {
                            let a = self.tail_pts[k];
                            let b = self.tail_pts[k + 1];
                            d_surf = d_surf.min(sd_round_cone(
                                p,
                                v3(a[0], a[1], a[2]),
                                v3(b[0], b[1], b[2]),
                                a[3],
                                b[3],
                            ));
                        }
                        let d_base = ((p.x - pose.tail_base.x).powi(2) + (p.y - pose.tail_base.y).powi(2)).sqrt();
                        if d_surf < 0.02 && d_base > *min_base_dist {
                            let d_tail = ((p.x - self.tail_cx).powi(2) + (p.y - self.tail_cy).powi(2)).sqrt();
                            if d_tail >= outer_radius_scale * pose.tail_curl {
                                return mat;
                            }
                            return 0;
                        }
                    }
                }
                MarkingRuleKind::TailSegment {
                    min_t,
                    max_t,
                    surface_margin,
                } => {
                    if !matches!(self.tail_spec.kind, TailKind::None | TailKind::FanFin)
                        && self.tail_segments > 0
                        && p.x >= self.tail_min_x
                        && p.x <= self.tail_max_x
                        && p.y >= self.tail_min_y
                        && p.y <= self.tail_max_y
                    {
                        let mut best_d = 1e6_f64;
                        let mut best_t = 0.0_f64;
                        for k in 0..self.tail_segments {
                            let a = self.tail_pts[k];
                            let b = self.tail_pts[k + 1];
                            let (ax, ay, az) = (a[0], a[1], a[2]);
                            let (bx, by, bz) = (b[0], b[1], b[2]);
                            let (abx, aby, abz) = (bx - ax, by - ay, bz - az);
                            let ab2 = abx * abx + aby * aby + abz * abz;
                            let u = if ab2 > 1e-8 {
                                clamp(
                                    ((p.x - ax) * abx + (p.y - ay) * aby + (p.z - az) * abz) / ab2,
                                    0.0,
                                    1.0,
                                )
                            } else {
                                0.0
                            };
                            let d_seg = sd_round_cone(p, v3(ax, ay, az), v3(bx, by, bz), a[3], b[3]);
                            if d_seg < best_d {
                                best_d = d_seg;
                                best_t = (k as f64 + u) / self.tail_segments as f64;
                            }
                        }
                        if best_d < *surface_margin && best_t >= *min_t && best_t <= *max_t {
                            return mat;
                        }
                    }
                }
                MarkingRuleKind::StripeSin {
                    space_head,
                    freq_x,
                    freq_y,
                    freq_z,
                    abs_z,
                    phase,
                    threshold,
                    min_x,
                    max_x,
                    min_y,
                    max_y,
                } => {
                    if *space_head && !in_head {
                        continue;
                    }
                    let sx = if *space_head { hx } else { p.x };
                    let sy = if *space_head { hy } else { p.y };
                    let sz = if *space_head {
                        if *abs_z { az } else { hz }
                    } else if *abs_z {
                        p.z.abs()
                    } else {
                        p.z
                    };
                    if min_x.is_some_and(|v| sx <= v)
                        || max_x.is_some_and(|v| sx >= v)
                        || min_y.is_some_and(|v| sy <= v)
                        || max_y.is_some_and(|v| sy >= v)
                    {
                        continue;
                    }
                    let val = (sx * freq_x + sy * freq_y + sz * freq_z + phase).sin();
                    if val > *threshold {
                        return mat;
                    }
                }
                MarkingRuleKind::SpherePatch { joint, offset, radius, ignore_z } => {
                    let j = get_joint(pose, Some(*joint));
                    let (cx, cy, cz) = (j.x + offset[0], j.y + offset[1], j.z + offset[2]);
                    let d_pat = if *ignore_z {
                        ((p.x - cx).powi(2) + (p.y - cy).powi(2)).sqrt()
                    } else {
                        ((p.x - cx).powi(2) + (p.y - cy).powi(2) + (p.z - cz).powi(2)).sqrt()
                    };
                    if d_pat < *radius {
                        return mat;
                    }
                }
                MarkingRuleKind::EllipsoidRegion {
                    space_head,
                    joint,
                    center,
                    radii,
                    mirror_z,
                } => {
                    if *space_head {
                        if !in_head { continue; }
                        let z_use = if *mirror_z { az } else { hz };
                        if sd_ellipsoid(
                            v3(hx, hy, z_use),
                            v3(center[0], center[1], center[2]),
                            radii[0],
                            radii[1],
                            radii[2],
                        ) < 0.0
                        {
                            return mat;
                        }
                    } else {
                        let j = get_joint(pose, *joint);
                        let z_use = if *mirror_z { p.z.abs() } else { p.z };
                        if sd_ellipsoid(
                            v3(p.x, p.y, z_use),
                            v3(j.x + center[0], j.y + center[1], j.z + center[2]),
                            radii[0],
                            radii[1],
                            radii[2],
                        ) < 0.0
                        {
                            return mat;
                        }
                    }
                }
            }
        }
        0
    }

    fn shade(&self, hit: &Hit, lighting: &SceneLighting) -> (f64, Rgb) {
        let idx = hit.mat as usize;
        let slot = self.spec.slots.get(idx).unwrap_or(&self.spec.slots[0]);
        let pal = self.theme_colors(&lighting.theme_id);
        let sculpt = compute_sculpt_lighting(hit, lighting);

        if slot.is_ink || slot.name == "ink" {
            let weight = if lighting.is_dark { 0.14 } else { 0.96 };
            return (weight, pal.ink);
        }

        let is_primary = slot.is_primary || slot.name == "primary";
        let (base_color, tonal) = if is_primary {
            let t = clamp(sculpt.lit, 0.0, 1.0);
            let rgb = if t < 0.5 {
                lerp_rgb(pal.shadow, pal.primary, t * 2.0)
            } else {
                lerp_rgb(pal.primary, pal.highlight, (t - 0.5) * 2.0)
            };
            (rgb, 0.0)
        } else {
            let rgb = *pal.by_slot.get(idx).unwrap_or(&pal.primary);
            let bias = if lighting.is_dark {
                slot.tonal_dark
            } else {
                slot.tonal_light
            };
            (rgb, bias)
        };

        finalize_shaded_color(base_color, tonal, &sculpt, is_primary, lighting)
    }
}
