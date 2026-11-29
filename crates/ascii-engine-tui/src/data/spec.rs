use std::collections::{HashMap, HashSet};

use crate::core::json::JsonValue;
use crate::core::math::Rgb;
use crate::core::scene::{PerchKind, StagePerch, WaterMode, WaterZone};

pub const MAX_SPEC_DEPTH: usize = 32;

pub fn is_valid_id(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() || b.len() > 32 {
        return false;
    }
    let first = b[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    b.iter()
        .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
}

pub fn is_valid_slot(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 24
        && b.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'_')
}

pub fn parse_hex_color(s: &str) -> Option<Rgb> {
    let b = s.as_bytes();
    if b.len() != 7 || b[0] != b'#' {
        return None;
    }
    let r = u8::from_str_radix(&s[1..3], 16).ok()?;
    let g = u8::from_str_radix(&s[3..5], 16).ok()?;
    let b_ch = u8::from_str_radix(&s[5..7], 16).ok()?;
    Some((r, g, b_ch))
}

fn scan_safety(v: &JsonValue, path: &str, depth: usize, errors: &mut Vec<String>) {
    if depth > MAX_SPEC_DEPTH {
        errors.push(format!("{path}: nesting depth exceeds {MAX_SPEC_DEPTH}"));
        return;
    }
    match v {
        JsonValue::Number(n) => {
            if !n.is_finite() {
                errors.push(format!("{path}: non-finite number"));
            }
        }
        JsonValue::Array(arr) => {
            for (i, item) in arr.iter().enumerate() {
                scan_safety(item, &format!("{path}[{i}]"), depth + 1, errors);
            }
        }
        JsonValue::Object(entries) => {
            for (k, val) in entries {
                if k == "__proto__" || k == "constructor" || k == "prototype" {
                    errors.push(format!("{path}: forbidden property key \"{k}\""));
                    continue;
                }
                scan_safety(val, &format!("{path}.{k}"), depth + 1, errors);
            }
        }
        _ => {}
    }
}

fn check_num(v: &JsonValue, path: &str, lo: f64, hi: f64, errors: &mut Vec<String>) -> Option<f64> {
    match v.as_f64() {
        Some(n) if n.is_finite() && n >= lo && n <= hi => Some(n),
        _ => {
            errors.push(format!("{path}: expected number in [{lo}, {hi}]"));
            None
        }
    }
}

fn opt_num(obj: &JsonValue, key: &str, path: &str, lo: f64, hi: f64, errors: &mut Vec<String>) -> Option<f64> {
    obj.get(key)
        .and_then(|v| check_num(v, &format!("{path}.{key}"), lo, hi, errors))
}

fn parse_vec2(v: &JsonValue, path: &str, lo: f64, hi: f64, errors: &mut Vec<String>) -> Option<[f64; 2]> {
    let Some(arr) = v.as_array() else {
        errors.push(format!("{path}: expected vec2 array"));
        return None;
    };
    if arr.len() != 2 {
        errors.push(format!("{path}: expected vec2 length 2"));
        return None;
    }
    let a = check_num(&arr[0], &format!("{path}[0]"), lo, hi, errors)?;
    let b = check_num(&arr[1], &format!("{path}[1]"), lo, hi, errors)?;
    Some([a, b])
}

fn parse_vec3(v: &JsonValue, path: &str, lo: f64, hi: f64, errors: &mut Vec<String>) -> Option<[f64; 3]> {
    let Some(arr) = v.as_array() else {
        errors.push(format!("{path}: expected vec3 array"));
        return None;
    };
    if arr.len() != 3 {
        errors.push(format!("{path}: expected vec3 length 3"));
        return None;
    }
    let a = check_num(&arr[0], &format!("{path}[0]"), lo, hi, errors)?;
    let b = check_num(&arr[1], &format!("{path}[1]"), lo, hi, errors)?;
    let c = check_num(&arr[2], &format!("{path}[2]"), lo, hi, errors)?;
    Some([a, b, c])
}

fn parse_rgb(v: &JsonValue, path: &str, errors: &mut Vec<String>) -> Option<Rgb> {
    let Some(arr) = v.as_array() else {
        errors.push(format!("{path}: expected [r, g, b]"));
        return None;
    };
    if arr.len() != 3 {
        errors.push(format!("{path}: expected [r, g, b]"));
        return None;
    }
    let r = check_num(&arr[0], &format!("{path}[0]"), 0.0, 255.0, errors)?;
    let g = check_num(&arr[1], &format!("{path}[1]"), 0.0, 255.0, errors)?;
    let b = check_num(&arr[2], &format!("{path}[2]"), 0.0, 255.0, errors)?;
    Some((r.round() as u8, g.round() as u8, b.round() as u8))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LocomotionKind {
    Quadruped,
    Biped,
    Swim,
    Hover,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JointName {
    Hip,
    Waist,
    Chest,
    NeckMid,
    Head,
    TailBase,
}

impl JointName {
    fn from_str(s: &str) -> Option<Self> {
        match s {
            "hip" => Some(JointName::Hip),
            "waist" => Some(JointName::Waist),
            "chest" => Some(JointName::Chest),
            "neckMid" => Some(JointName::NeckMid),
            "head" => Some(JointName::Head),
            "tailBase" => Some(JointName::TailBase),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum BodyPointSpec {
    Fixed([f64; 3]),
    JointRef {
        joint: Option<JointName>,
        offset: Option<[f64; 3]>,
    },
}

fn parse_body_point(v: &JsonValue, path: &str, errors: &mut Vec<String>) -> Option<BodyPointSpec> {
    if v.as_array().is_some() {
        return parse_vec3(v, path, -5.0, 5.0, errors).map(BodyPointSpec::Fixed);
    }
    if v.as_object().is_some() {
        let joint = match v.get_str("joint") {
            Some(j) => match JointName::from_str(j) {
                Some(jn) => Some(jn),
                None => {
                    errors.push(format!("{path}.joint: unknown joint \"{j}\""));
                    None
                }
            },
            None => None,
        };
        let offset = v
            .get("offset")
            .and_then(|ov| parse_vec3(ov, &format!("{path}.offset"), -5.0, 5.0, errors));
        return Some(BodyPointSpec::JointRef { joint, offset });
    }
    errors.push(format!("{path}: expected [x,y,z] or {{joint, offset}}"));
    None
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartSpace {
    Body,
    Head,
    Ear,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartShape {
    RoundCone,
    Capsule,
    Ellipsoid,
    Sphere,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartOp {
    Smin,
    Union,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartWhen {
    Always,
    Tongue,
    NotNap,
}

#[derive(Clone, Debug)]
pub struct SdfCarveSpec {
    pub is_sphere: bool,
    pub center: [f64; 3],
    pub radii: [f64; 3],
    pub radius: f64,
}

#[derive(Clone, Debug)]
pub struct SdfPartSpec {
    pub id: String,
    pub space: PartSpace,
    pub shape: PartShape,
    pub op: PartOp,
    pub k: f64,
    pub mirror_z: bool,
    pub when: PartWhen,
    pub a: Option<BodyPointSpec>,
    pub b: Option<BodyPointSpec>,
    pub dynamic_b: Option<[f64; 3]>,
    pub ra: Option<f64>,
    pub rb: Option<f64>,
    pub r: Option<f64>,
    pub center: Option<BodyPointSpec>,
    pub radii: Option<[f64; 3]>,
    pub radius: Option<f64>,
    pub scale: Option<[f64; 3]>,
    pub pivot: Option<[f64; 3]>,
    pub carve: Option<SdfCarveSpec>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TailKind {
    None,
    Curled,
    SCurve,
    FanFin,
    Plume,
    Stub,
}

#[derive(Clone, Debug)]
pub struct TailSpec {
    pub kind: TailKind,
    pub segments: usize,
    pub radius_start: f64,
    pub radius_end: f64,
    pub blend_k: f64,
    pub curl_radius_x: f64,
    pub curl_radius_y: f64,
    pub center_offset_x: f64,
    pub center_offset_y: f64,
    pub start_angle: f64,
    pub sweep_angle: f64,
    pub shrink_rate: f64,
    pub nap_curl: f64,
    pub base_pitch: f64,
    pub wag_z_amp: f64,
    pub wag_z_bias: f64,
    pub bound_r2: f64,
    pub base_lift: f64,
    pub nap_floor_curl: Option<bool>,
    pub length: Option<f64>,
    pub spread_y: f64,
    pub fan_rays: usize,
    pub arch_height: Option<f64>,
    pub sway_amp: f64,
}

impl Default for TailSpec {
    fn default() -> Self {
        Self {
            kind: TailKind::None,
            segments: 7,
            radius_start: 0.055,
            radius_end: 0.022,
            blend_k: 0.045,
            curl_radius_x: 0.16,
            curl_radius_y: 0.16,
            center_offset_x: -0.05,
            center_offset_y: 0.19,
            start_angle: -std::f64::consts::PI * 0.42,
            sweep_angle: std::f64::consts::PI * 1.56,
            shrink_rate: 0.28,
            nap_curl: 0.22,
            base_pitch: 0.06,
            wag_z_amp: 0.2,
            wag_z_bias: 0.04,
            bound_r2: 0.16,
            base_lift: 0.85,
            nap_floor_curl: None,
            length: None,
            spread_y: 0.24,
            fan_rays: 4,
            arch_height: None,
            sway_amp: 0.06,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QuadGaitMode {
    Walk,
    Gallop,
    Bound,
}

#[derive(Clone, Debug)]
pub struct QuadGaitSpec {
    pub trot_threshold: f64,
    pub trot_blend_width: f64,
    pub walk_swing_duty: f64,
    pub trot_swing_duty: f64,
    pub min_foot_travel: f64,
    pub max_foot_travel: f64,
    pub foot_travel_speed_gain: f64,
    pub max_reach_ahead: f64,
    pub front_reach_bonus: f64,
    pub min_lift: f64,
    pub max_lift: f64,
    pub lift_max_speed: f64,
    pub tether_radius: f64,
    pub mode: QuadGaitMode,
    pub gallop_threshold: Option<f64>,
    pub bound_cycle_sec: Option<f64>,
    pub bound_height: Option<f64>,
    pub bound_pitch_amp: Option<f64>,
    pub bound_crouch: Option<f64>,
    pub bound_lead_lag: Option<f64>,
    pub bound_flight_duty: Option<f64>,
    pub bound_stride: Option<f64>,
    pub bound_spine_flex: Option<f64>,
}

impl Default for QuadGaitSpec {
    fn default() -> Self {
        Self {
            trot_threshold: 0.62,
            trot_blend_width: 0.42,
            walk_swing_duty: 0.32,
            trot_swing_duty: 0.44,
            min_foot_travel: 0.3,
            max_foot_travel: 0.44,
            foot_travel_speed_gain: 0.09,
            max_reach_ahead: 0.23,
            front_reach_bonus: 0.018,
            min_lift: 0.062,
            max_lift: 0.135,
            lift_max_speed: 1.95,
            tether_radius: 0.32,
            mode: QuadGaitMode::Walk,
            gallop_threshold: None,
            bound_cycle_sec: None,
            bound_height: None,
            bound_pitch_amp: None,
            bound_crouch: None,
            bound_lead_lag: None,
            bound_flight_duty: None,
            bound_stride: None,
            bound_spine_flex: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct QuadLegRadii {
    pub front_upper: [f64; 2],
    pub front_lower: [f64; 2],
    pub hind_upper: [f64; 2],
    pub hind_mid: [f64; 2],
    pub hind_lower: [f64; 2],
    pub paw: [f64; 3],
    pub paw_forward_offset: f64,
    pub blend_k: f64,
    pub hide_on_nap: bool,
}

#[derive(Clone, Debug)]
pub struct QuadHindLengths {
    pub femur_stand: f64,
    pub femur_fold: f64,
    pub tibia: f64,
    pub metatarsal: f64,
}

#[derive(Clone, Debug)]
pub struct QuadrupedRigSpec {
    pub sockets: [(f64, f64); 4],
    pub front_root_offset: [f64; 3],
    pub hind_root_offset: [f64; 3],
    pub front_lengths: [f64; 2],
    pub front_min_mid_y: f64,
    pub hind_lengths: QuadHindLengths,
    pub gait: QuadGaitSpec,
    pub leg_radii: QuadLegRadii,
    pub sit_front_x: f64,
    pub sit_hind_x: f64,
    pub nap_front_x: f64,
    pub nap_hind_x: f64,
    pub stretch_front_x: f64,
    pub stretch_hind_x: f64,
}

#[derive(Clone, Debug)]
pub struct WingSpec {
    pub root_offset: [f64; 3],
    pub tip_offset: [f64; 3],
    pub ra: f64,
    pub rb: f64,
    pub flap_freq: f64,
    pub flap_amp: f64,
}

#[derive(Clone, Debug)]
pub struct BipedRigSpec {
    pub stance_z: f64,
    pub hip_offset: [f64; 2],
    pub step_stride: f64,
    pub step_lift: f64,
    pub waddle_roll: f64,
    pub leg_radii: [f64; 2],
    pub foot: [f64; 3],
    pub foot_forward_offset: f64,
    pub blend_k: f64,
    pub hide_on_nap: bool,
    pub wing: Option<WingSpec>,
}

#[derive(Clone, Debug)]
pub struct SwimFinSpec {
    pub attach: JointName,
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub ra: f64,
    pub rb: f64,
    pub mirror_z: bool,
    pub wave_amp: f64,
}

#[derive(Clone, Debug)]
pub struct SwimRigSpec {
    pub base_altitude: f64,
    pub bob_amp: f64,
    pub bob_freq: f64,
    pub undulate_freq: f64,
    pub undulate_amp: f64,
    pub depth_min: f64,
    pub depth_max: f64,
    pub vertical_speed: f64,
    pub pitch_gain: f64,
    pub bank_gain: f64,
    pub fins: Vec<SwimFinSpec>,
}

#[derive(Clone, Debug)]
pub struct PerchLegsSpec {
    pub stance_z: f64,
    pub hip_offset: [f64; 2],
    pub leg_radii: [f64; 2],
    pub foot: [f64; 3],
}

#[derive(Clone, Debug)]
pub struct HoverRigSpec {
    pub base_altitude: f64,
    pub bob_amp: f64,
    pub bob_freq: f64,
    pub wing_flap_freq: f64,
    pub wing_flap_amp: f64,
    pub flight_min: f64,
    pub flight_max: f64,
    pub vertical_speed: f64,
    pub glide_threshold: f64,
    pub pitch_gain: f64,
    pub bank_gain: f64,
    pub can_perch: bool,
    pub folded_wing_tip: Option<[f64; 3]>,
    pub glide_boost: f64,
    pub wing: Option<WingSpec>,
    pub perch_legs: Option<PerchLegsSpec>,
}

#[derive(Clone, Debug)]
pub struct AquaticModeSpec {
    pub swim_speed: [f64; 2],
    pub swim_zoomies_speed: f64,
    pub vertical_speed: f64,
    pub pitch_gain: f64,
    pub bank_gain: f64,
    pub swim_pose: Option<PoseTargetSpec>,
    pub wing_stroke_freq: f64,
    pub wing_stroke_amp: f64,
    pub undulate_freq: f64,
    pub undulate_amp: f64,
    pub trail_legs: bool,
    pub prefer_water: f64,
}

#[derive(Clone, Debug)]
pub struct PoseTargetSpec {
    pub hip: Option<[f64; 2]>,
    pub chest: Option<[f64; 2]>,
    pub head: Option<[f64; 2]>,
    pub head_pitch: Option<f64>,
    pub bob_freq: Option<f64>,
    pub bob_amp: f64,
}

#[derive(Clone, Debug)]
pub struct SpineSpec {
    pub hip: [f64; 2],
    pub chest: [f64; 2],
    pub head: [f64; 2],
    pub waist_arch: f64,
    pub neck_t: f64,
    pub tail_base_offset: [f64; 2],
    pub bend_hip_z: f64,
    pub bend_waist_z: f64,
    pub bend_chest_z: f64,
    pub bend_head_z: f64,
    pub head_yaw_scale: f64,
    pub base_head_pitch: f64,
    pub breath_freq: f64,
    pub nap_breath_freq: f64,
    pub breath_amp: f64,
}

#[derive(Clone, Debug)]
pub struct RigSpec {
    pub paw_y: f64,
    pub spine: SpineSpec,
    pub quadruped: Option<QuadrupedRigSpec>,
    pub biped: Option<BipedRigSpec>,
    pub swim: Option<SwimRigSpec>,
    pub hover: Option<HoverRigSpec>,
    pub aquatic: Option<AquaticModeSpec>,
    pub poses: HashMap<String, PoseTargetSpec>,
}

#[derive(Clone, Debug)]
pub struct CollarSpec {
    pub enabled_by_default: bool,
    pub material: String,
    pub bell_material: String,
    pub radius: f64,
    pub half_width: f64,
    pub bell_radius: f64,
    pub bell_offset: f64,
    pub max_bound_dist2: f64,
}

#[derive(Clone, Debug)]
pub struct BoundsSpec {
    pub bound_radius: f64,
    pub mid_y: f64,
    pub nap_mid_y_drop: f64,
    pub hit_radius: f64,
    pub overlap_radius: f64,
    pub shadow_enabled: bool,
    pub rx_min: f64,
    pub rx_span: f64,
    pub ry_min: f64,
    pub ry_span: f64,
}

impl Default for BoundsSpec {
    fn default() -> Self {
        Self {
            bound_radius: 0.96,
            mid_y: 0.46,
            nap_mid_y_drop: 0.16,
            hit_radius: 0.5,
            overlap_radius: 0.68,
            shadow_enabled: true,
            rx_min: 0.24,
            rx_span: 0.24,
            ry_min: 0.09,
            ry_span: 0.08,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MaterialSlotSpec {
    pub name: String,
    pub is_primary: bool,
    pub is_ink: bool,
    pub tonal_dark: f64,
    pub tonal_light: f64,
}

#[derive(Clone, Debug)]
pub struct NoseSpec {
    pub material: String,
    pub center: [f64; 3],
    pub radii: [f64; 3],
}

#[derive(Clone, Debug)]
pub struct IrisSpec {
    pub material: String,
    pub center: [f64; 3],
    pub radii: [f64; 3],
}

#[derive(Clone, Debug)]
pub struct HappyArchSpec {
    pub x: f64,
    pub y: f64,
    pub curve: f64,
    pub half_w: f64,
    pub thick: f64,
    pub min_z: f64,
    pub material: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ClosedLineSpec {
    pub x: f64,
    pub y: f64,
    pub half_w: f64,
    pub thick: f64,
    pub min_z: f64,
    pub material: Option<String>,
}

#[derive(Clone, Debug)]
pub struct EyesSpec {
    pub material: String,
    pub center: [f64; 3],
    pub radii: [f64; 3],
    pub iris: Option<IrisSpec>,
    pub happy_arch: Option<HappyArchSpec>,
    pub closed_line: Option<ClosedLineSpec>,
}

#[derive(Clone, Debug)]
pub struct MouthSpec {
    pub material: Option<String>,
    pub x_range: [f64; 2],
    pub y_base: f64,
    pub slope: f64,
    pub x_ref: f64,
    pub thick: f64,
    pub z_range: [f64; 2],
}

#[derive(Clone, Debug)]
pub struct BrowSpec {
    pub material: String,
    pub center: [f64; 3],
    pub radius: f64,
    pub radius_overrides: HashMap<String, f64>,
    pub y_scale: f64,
}

#[derive(Clone, Debug)]
pub struct EarInnerSpec {
    pub material: String,
    pub pivot: [f64; 3],
    pub y_range: [f64; 2],
    pub min_x: f64,
    pub max_abs_z: f64,
}

#[derive(Clone, Debug, Default)]
pub struct FaceMaterialsSpec {
    pub nose: Option<NoseSpec>,
    pub eyes: Option<EyesSpec>,
    pub mouth: Option<MouthSpec>,
    pub brow: Option<BrowSpec>,
    pub ear_inner: Option<EarInnerSpec>,
}

#[derive(Clone, Debug)]
pub enum MarkingRuleKind {
    HeadPlane {
        min_x: Option<f64>,
        max_x: Option<f64>,
        y_cut: f64,
        y_slope: f64,
        x_ref: f64,
        below: bool,
    },
    HeadRegion {
        min_x: Option<f64>,
        max_x: Option<f64>,
        min_y: Option<f64>,
        max_y: Option<f64>,
        min_z: Option<f64>,
        max_z: Option<f64>,
        abs_z: bool,
    },
    Paws {
        max_y: f64,
        max_nap: f64,
    },
    ChestFront {
        chest_x_offset: f64,
        head_y_margin: f64,
        min_y: f64,
    },
    Belly {
        hip_x_margin: f64,
        chest_x_margin: f64,
        below_spine: f64,
    },
    TailOuter {
        min_base_dist: f64,
        outer_radius_scale: f64,
    },
    TailSegment {
        min_t: f64,
        max_t: f64,
        surface_margin: f64,
    },
    StripeSin {
        space_head: bool,
        freq_x: f64,
        freq_y: f64,
        freq_z: f64,
        abs_z: bool,
        phase: f64,
        threshold: f64,
        min_x: Option<f64>,
        max_x: Option<f64>,
        min_y: Option<f64>,
        max_y: Option<f64>,
    },
    SpherePatch {
        joint: JointName,
        offset: [f64; 3],
        radius: f64,
        ignore_z: bool,
    },
    EllipsoidRegion {
        space_head: bool,
        joint: Option<JointName>,
        center: [f64; 3],
        radii: [f64; 3],
        mirror_z: bool,
    },
}

#[derive(Clone, Debug)]
pub struct MarkingRuleSpec {
    pub variants: Option<Vec<String>>,
    pub material: String,
    pub kind: MarkingRuleKind,
}

#[derive(Clone, Debug, Default)]
pub struct VariantPartOverride {
    pub hidden: bool,
    pub a: Option<BodyPointSpec>,
    pub b: Option<BodyPointSpec>,
    pub ra: Option<f64>,
    pub rb: Option<f64>,
    pub r: Option<f64>,
    pub center: Option<BodyPointSpec>,
    pub radii: Option<[f64; 3]>,
    pub radius: Option<f64>,
    pub scale: Option<[f64; 3]>,
    pub pivot: Option<[f64; 3]>,
    pub k: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct TailOverrideSpec {
    pub kind: Option<TailKind>,
    pub segments: Option<usize>,
    pub radius_start: Option<f64>,
    pub radius_end: Option<f64>,
    pub blend_k: Option<f64>,
    pub base_pitch: Option<f64>,
    pub base_lift: Option<f64>,
    pub nap_floor_curl: Option<bool>,
    pub nap_curl: Option<f64>,
    pub length: Option<f64>,
    pub sway_amp: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct VariantSpec {
    pub label_en: String,
    pub label_ja: Option<String>,
    pub palettes: HashMap<String, HashMap<String, Rgb>>,
    pub size_scale: f64,
    pub part_overrides: HashMap<String, VariantPartOverride>,
    pub extra_parts: Vec<SdfPartSpec>,
    pub face_overrides: Option<FaceMaterialsSpec>,
    pub tail_override: Option<TailOverrideSpec>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BallReaction {
    Fetch,
    Bat,
    Curious,
    Flee,
    Ignore,
}

#[derive(Clone, Debug)]
pub struct BehaviorSpec {
    pub default_behavior: String,
    pub supported: Vec<String>,
    pub cruise_min: f64,
    pub cruise_max: f64,
    pub zoomies_speed: f64,
    pub pace_variation: f64,
    pub burst_chance: f64,
    pub min_turn_radius: f64,
    pub can_perch: bool,
    pub perch_chance: f64,
    pub max_perch_lift: f64,
    pub ball_reaction: BallReaction,
    pub pet_glyphs: Vec<char>,
    pub voice_glyph: char,
    pub sleep_glyph: char,
    pub day_weights: HashMap<String, Vec<(String, f64)>>,
}

impl Default for BehaviorSpec {
    fn default() -> Self {
        Self {
            default_behavior: "trot".to_string(),
            supported: vec![
                "trot".to_string(),
                "sit".to_string(),
                "nap".to_string(),
                "sniff".to_string(),
                "stretch".to_string(),
            ],
            cruise_min: 0.55,
            cruise_max: 0.83,
            zoomies_speed: 1.7,
            pace_variation: 0.22,
            burst_chance: 0.14,
            min_turn_radius: 0.82,
            can_perch: false,
            perch_chance: 0.35,
            max_perch_lift: 0.14,
            ball_reaction: BallReaction::Curious,
            pet_glyphs: vec!['*'],
            voice_glyph: '!',
            sleep_glyph: 'z',
            day_weights: HashMap::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct AnimalSpecV1 {
    pub id: String,
    pub label_en: String,
    pub label_ja: Option<String>,
    pub locomotion: LocomotionKind,
    pub default_size: f64,
    pub default_variant: String,
    pub bounds: BoundsSpec,
    pub collar: Option<CollarSpec>,
    pub rig: RigSpec,
    pub head_bound_r2: f64,
    pub head_blend_k: f64,
    pub parts: Vec<SdfPartSpec>,
    pub tail: TailSpec,
    pub slots: Vec<MaterialSlotSpec>,
    pub face: FaceMaterialsSpec,
    pub markings: Vec<MarkingRuleSpec>,
    pub variants: HashMap<String, VariantSpec>,
    pub variant_order: Vec<String>,
    pub behavior: BehaviorSpec,
}

impl AnimalSpecV1 {
    pub fn display_label(&self) -> String {
        match &self.label_ja {
            Some(ja) => format!("{} / {}", self.label_en, ja),
            None => self.label_en.clone(),
        }
    }
}

pub fn parse_animal_spec(raw: &JsonValue) -> Result<AnimalSpecV1, String> {
    let mut errors = Vec::new();
    scan_safety(raw, "animal", 0, &mut errors);
    if raw.as_object().is_none() {
        return Err("animal: root must be a JSON object".to_string());
    }
    if raw.get_f64("schemaVersion") != Some(1.0) {
        errors.push("animal.schemaVersion: must be 1".to_string());
    }
    let id = raw.get_str("id").unwrap_or("").to_string();
    if !is_valid_id(&id) {
        errors.push("animal.id: must match ^[a-z0-9][a-z0-9_-]{0,31}$".to_string());
    }

    let (label_en, label_ja) = match raw.get("label") {
        Some(l) if l.as_object().is_some() => {
            let en = l.get_str("en").unwrap_or("").trim().to_string();
            if en.is_empty() {
                errors.push("animal.label.en: required non-empty string".to_string());
            }
            (en, l.get_str("ja").map(|s| s.to_string()))
        }
        _ => {
            errors.push("animal.label: required object".to_string());
            (String::new(), None)
        }
    };

    let locomotion = match raw.get_str("locomotion") {
        Some("quadruped") => LocomotionKind::Quadruped,
        Some("biped") => LocomotionKind::Biped,
        Some("swim") => LocomotionKind::Swim,
        Some("hover") => LocomotionKind::Hover,
        _ => {
            errors.push("animal.locomotion: must be quadruped | biped | swim | hover".to_string());
            LocomotionKind::Quadruped
        }
    };

    let default_size = raw
        .get("defaultSize")
        .and_then(|v| check_num(v, "animal.defaultSize", 0.2, 3.0, &mut errors))
        .unwrap_or(1.0);

    let default_variant = raw.get_str("defaultVariant").unwrap_or("").to_string();
    if !is_valid_id(&default_variant) {
        errors.push("animal.defaultVariant: invalid id".to_string());
    }

    let mut bounds = BoundsSpec::default();
    if let Some(b) = raw.get("bounds") {
        if let Some(v) = opt_num(b, "boundRadius", "animal.bounds", 0.3, 3.0, &mut errors) {
            bounds.bound_radius = v;
        }
        if let Some(v) = opt_num(b, "midY", "animal.bounds", -1.0, 2.0, &mut errors) {
            bounds.mid_y = v;
        }
        if let Some(v) = opt_num(b, "napMidYDrop", "animal.bounds", -0.5, 1.0, &mut errors) {
            bounds.nap_mid_y_drop = v;
        }
        if let Some(v) = opt_num(b, "hitRadius", "animal.bounds", 0.1, 2.0, &mut errors) {
            bounds.hit_radius = v;
        }
        if let Some(v) = opt_num(b, "overlapRadius", "animal.bounds", 0.1, 2.0, &mut errors) {
            bounds.overlap_radius = v;
        }
        if let Some(sh) = b.get("shadow") {
            if let Some(en) = sh.get_bool("enabled") {
                bounds.shadow_enabled = en;
            }
            if let Some(v) = opt_num(sh, "rxMin", "animal.bounds.shadow", 0.02, 1.5, &mut errors) {
                bounds.rx_min = v;
            }
            if let Some(v) = opt_num(sh, "rxSpan", "animal.bounds.shadow", 0.0, 1.5, &mut errors) {
                bounds.rx_span = v;
            }
            if let Some(v) = opt_num(sh, "ryMin", "animal.bounds.shadow", 0.02, 1.0, &mut errors) {
                bounds.ry_min = v;
            }
            if let Some(v) = opt_num(sh, "rySpan", "animal.bounds.shadow", 0.0, 1.0, &mut errors) {
                bounds.ry_span = v;
            }
        }
    }

    let collar = raw
        .get("accessories")
        .and_then(|a| a.get("collar"))
        .map(|c| CollarSpec {
            enabled_by_default: c.get_bool("enabledByDefault").unwrap_or(true),
            material: c.get_str("material").unwrap_or("collar").to_string(),
            bell_material: c.get_str("bellMaterial").unwrap_or("bell").to_string(),
            radius: opt_num(c, "radius", "animal.accessories.collar", 0.02, 0.5, &mut errors).unwrap_or(0.132),
            half_width: opt_num(c, "halfWidth", "animal.accessories.collar", 0.005, 0.2, &mut errors).unwrap_or(0.032),
            bell_radius: opt_num(c, "bellRadius", "animal.accessories.collar", 0.005, 0.15, &mut errors).unwrap_or(0.032),
            bell_offset: opt_num(c, "bellOffset", "animal.accessories.collar", 0.02, 0.5, &mut errors).unwrap_or(0.135),
            max_bound_dist2: opt_num(c, "maxBoundDist2", "animal.accessories.collar", 0.01, 0.5, &mut errors).unwrap_or(0.09),
        });

    let rig = parse_rig_spec(raw.get("rig"), &mut errors);

    let geom = raw.get("geometry");
    let head_bound_r2 = geom
        .and_then(|g| g.get_f64("headBoundR2"))
        .unwrap_or(0.34);
    let head_blend_k = geom
        .and_then(|g| g.get_f64("headBlendK"))
        .unwrap_or(0.055);
    let parts = parse_parts(geom.and_then(|g| g.get("parts")), &mut errors);
    let tail = parse_tail(geom.and_then(|g| g.get("tail")), &mut errors);

    let (slots, face, markings) = parse_materials(raw.get("materials"), &mut errors);
    let (variants, variant_order) = parse_variants(raw.get("variants"), &default_variant, &mut errors);
    let behavior = parse_behavior(raw.get("behavior"));

    if !errors.is_empty() {
        return Err(format!("Invalid AnimalSpecV1:\n- {}", errors.join("\n- ")));
    }

    Ok(AnimalSpecV1 {
        id,
        label_en,
        label_ja,
        locomotion,
        default_size,
        default_variant,
        bounds,
        collar,
        rig,
        head_bound_r2,
        head_blend_k,
        parts,
        tail,
        slots,
        face,
        markings,
        variants,
        variant_order,
        behavior,
    })
}

fn parse_rig_spec(rig_opt: Option<&JsonValue>, errors: &mut Vec<String>) -> RigSpec {
    let Some(rig) = rig_opt.filter(|v| v.as_object().is_some()) else {
        errors.push("animal.rig: required object".to_string());
        return RigSpec {
            paw_y: 0.035,
            spine: SpineSpec {
                hip: [-0.25, 0.45],
                chest: [0.2, 0.45],
                head: [0.35, 0.7],
                waist_arch: 0.014,
                neck_t: 0.52,
                tail_base_offset: [-0.13, 0.07],
                bend_hip_z: -0.12,
                bend_waist_z: -0.04,
                bend_chest_z: 0.09,
                bend_head_z: 0.26,
                head_yaw_scale: 1.15,
                base_head_pitch: 0.03,
                breath_freq: 2.8,
                nap_breath_freq: 1.8,
                breath_amp: 0.005,
            },
            quadruped: None,
            biped: None,
            swim: None,
            hover: None,
            aquatic: None,
            poses: HashMap::new(),
        };
    };

    let paw_y = opt_num(rig, "pawY", "animal.rig", 0.0, 0.5, errors).unwrap_or(0.035);
    let spine = if let Some(sp) = rig.get("spine") {
        let hip = sp
            .get("hip")
            .and_then(|v| parse_vec2(v, "animal.rig.spine.hip", -2.0, 2.0, errors))
            .unwrap_or_else(|| {
                errors.push("animal.rig.spine.hip: required".to_string());
                [-0.25, 0.45]
            });
        let chest = sp
            .get("chest")
            .and_then(|v| parse_vec2(v, "animal.rig.spine.chest", -2.0, 2.0, errors))
            .unwrap_or_else(|| {
                errors.push("animal.rig.spine.chest: required".to_string());
                [0.2, 0.45]
            });
        let head = sp
            .get("head")
            .and_then(|v| parse_vec2(v, "animal.rig.spine.head", -2.0, 3.0, errors))
            .unwrap_or_else(|| {
                errors.push("animal.rig.spine.head: required".to_string());
                [0.35, 0.7]
            });
        let tail_base_offset = sp
            .get("tailBaseOffset")
            .and_then(|v| parse_vec2(v, "animal.rig.spine.tailBaseOffset", -1.0, 1.0, errors))
            .unwrap_or([-0.13, 0.07]);
        SpineSpec {
            hip,
            chest,
            head,
            waist_arch: sp.get_f64("waistArch").unwrap_or(0.014),
            neck_t: sp.get_f64("neckT").unwrap_or(0.52),
            tail_base_offset,
            bend_hip_z: sp.get_f64("bendHipZ").unwrap_or(-0.12),
            bend_waist_z: sp.get_f64("bendWaistZ").unwrap_or(-0.04),
            bend_chest_z: sp.get_f64("bendChestZ").unwrap_or(0.09),
            bend_head_z: sp.get_f64("bendHeadZ").unwrap_or(0.26),
            head_yaw_scale: sp.get_f64("headYawScale").unwrap_or(1.15),
            base_head_pitch: sp.get_f64("baseHeadPitch").unwrap_or(0.03),
            breath_freq: sp.get_f64("breathFreq").unwrap_or(2.8),
            nap_breath_freq: sp.get_f64("napBreathFreq").unwrap_or(1.8),
            breath_amp: sp.get_f64("breathAmp").unwrap_or(0.005),
        }
    } else {
        errors.push("animal.rig.spine: required object".to_string());
        SpineSpec {
            hip: [-0.25, 0.45],
            chest: [0.2, 0.45],
            head: [0.35, 0.7],
            waist_arch: 0.014,
            neck_t: 0.52,
            tail_base_offset: [-0.13, 0.07],
            bend_hip_z: -0.12,
            bend_waist_z: -0.04,
            bend_chest_z: 0.09,
            bend_head_z: 0.26,
            head_yaw_scale: 1.15,
            base_head_pitch: 0.03,
            breath_freq: 2.8,
            nap_breath_freq: 1.8,
            breath_amp: 0.005,
        }
    };

    let quadruped = rig.get("quadruped").and_then(|q| {
        let socks_arr = q.get("sockets").and_then(|v| v.as_array())?;
        if socks_arr.len() != 4 {
            errors.push("animal.rig.quadruped.sockets: expected 4 entries".to_string());
            return None;
        }
        let s0 = parse_vec2(&socks_arr[0], "sockets[0]", -2.0, 2.0, errors)?;
        let s1 = parse_vec2(&socks_arr[1], "sockets[1]", -2.0, 2.0, errors)?;
        let s2 = parse_vec2(&socks_arr[2], "sockets[2]", -2.0, 2.0, errors)?;
        let s3 = parse_vec2(&socks_arr[3], "sockets[3]", -2.0, 2.0, errors)?;
        let fro = q
            .get("frontRootOffset")
            .and_then(|v| parse_vec3(v, "frontRootOffset", -1.0, 1.0, errors))
            .unwrap_or([0.075, -0.035, 0.088]);
        let hro = q
            .get("hindRootOffset")
            .and_then(|v| parse_vec3(v, "hindRootOffset", -1.0, 1.0, errors))
            .unwrap_or([-0.01, -0.02, 0.092]);
        let fl = q
            .get("frontLengths")
            .and_then(|v| parse_vec2(v, "frontLengths", 0.01, 1.5, errors))
            .unwrap_or([0.23, 0.245]);
        let hl_obj = q.get("hindLengths");
        let hind_lengths = QuadHindLengths {
            femur_stand: hl_obj.and_then(|v| v.get_f64("femurStand")).unwrap_or(0.195),
            femur_fold: hl_obj.and_then(|v| v.get_f64("femurFold")).unwrap_or(0.165),
            tibia: hl_obj.and_then(|v| v.get_f64("tibia")).unwrap_or(0.185),
            metatarsal: hl_obj.and_then(|v| v.get_f64("metatarsal")).unwrap_or(0.195),
        };
        let mut gait = QuadGaitSpec::default();
        if let Some(g) = q.get("gait") {
            if let Some(v) = g.get_f64("trotThreshold") { gait.trot_threshold = v; }
            if let Some(v) = g.get_f64("trotBlendWidth") { gait.trot_blend_width = v; }
            if let Some(v) = g.get_f64("walkSwingDuty") { gait.walk_swing_duty = v; }
            if let Some(v) = g.get_f64("trotSwingDuty") { gait.trot_swing_duty = v; }
            if let Some(v) = g.get_f64("minFootTravel") { gait.min_foot_travel = v; }
            if let Some(v) = g.get_f64("maxFootTravel") { gait.max_foot_travel = v; }
            if let Some(v) = g.get_f64("footTravelSpeedGain") { gait.foot_travel_speed_gain = v; }
            if let Some(v) = g.get_f64("maxReachAhead") { gait.max_reach_ahead = v; }
            if let Some(v) = g.get_f64("frontReachBonus") { gait.front_reach_bonus = v; }
            if let Some(v) = g.get_f64("minLift") { gait.min_lift = v; }
            if let Some(v) = g.get_f64("maxLift") { gait.max_lift = v; }
            if let Some(v) = g.get_f64("liftMaxSpeed") { gait.lift_max_speed = v; }
            if let Some(v) = g.get_f64("tetherRadius") { gait.tether_radius = v; }
            if let Some(mode) = g.get_str("mode") {
                match mode {
                    "bound" => gait.mode = QuadGaitMode::Bound,
                    "gallop" => gait.mode = QuadGaitMode::Gallop,
                    "walk" => gait.mode = QuadGaitMode::Walk,
                    _ => errors.push("animal.rig.quadruped.gait.mode: must be walk | gallop | bound".to_string()),
                }
            }
            if let Some(v) = g.get_f64("gallopThreshold") {
                if !(0.3..=4.0).contains(&v) {
                    errors.push("animal.rig.quadruped.gait.gallopThreshold: expected number in [0.3, 4.0]".to_string());
                } else {
                    gait.gallop_threshold = Some(v);
                }
            }
            if let Some(v) = g.get_f64("boundCycleSec") {
                if !(0.2..=2.0).contains(&v) {
                    errors.push("animal.rig.quadruped.gait.boundCycleSec: expected number in [0.2, 2.0]".to_string());
                } else {
                    gait.bound_cycle_sec = Some(v);
                }
            }
            if let Some(v) = g.get_f64("boundHeight") {
                if !(0.02..=1.5).contains(&v) {
                    errors.push("animal.rig.quadruped.gait.boundHeight: expected number in [0.02, 1.5]".to_string());
                } else {
                    gait.bound_height = Some(v);
                }
            }
            if let Some(v) = g.get_f64("boundPitchAmp") {
                if !(0.0..=0.8).contains(&v) {
                    errors.push("animal.rig.quadruped.gait.boundPitchAmp: expected number in [0.0, 0.8]".to_string());
                } else {
                    gait.bound_pitch_amp = Some(v);
                }
            }
            if let Some(v) = g.get_f64("boundCrouch") {
                if !(0.0..=0.2).contains(&v) {
                    errors.push("animal.rig.quadruped.gait.boundCrouch: expected number in [0.0, 0.2]".to_string());
                } else {
                    gait.bound_crouch = Some(v);
                }
            }
            if let Some(v) = g.get_f64("boundLeadLag") {
                if !(0.0..=0.35).contains(&v) {
                    errors.push("animal.rig.quadruped.gait.boundLeadLag: expected number in [0.0, 0.35]".to_string());
                } else {
                    gait.bound_lead_lag = Some(v);
                }
            }
            if let Some(v) = g.get_f64("boundFlightDuty") {
                if !(0.25..=0.85).contains(&v) {
                    errors.push("animal.rig.quadruped.gait.boundFlightDuty: expected number in [0.25, 0.85]".to_string());
                } else {
                    gait.bound_flight_duty = Some(v);
                }
            }
            if let Some(v) = g.get_f64("boundStride") {
                if !(0.5..=2.2).contains(&v) {
                    errors.push("animal.rig.quadruped.gait.boundStride: expected number in [0.5, 2.2]".to_string());
                } else {
                    gait.bound_stride = Some(v);
                }
            }
            if let Some(v) = g.get_f64("boundSpineFlex") {
                if !(0.0..=0.4).contains(&v) {
                    errors.push("animal.rig.quadruped.gait.boundSpineFlex: expected number in [0.0, 0.4]".to_string());
                } else {
                    gait.bound_spine_flex = Some(v);
                }
            }
        }
        let lr = q.get("legRadii");
        let leg_radii = QuadLegRadii {
            front_upper: lr
                .and_then(|o| o.get("frontUpper"))
                .and_then(|v| parse_vec2(v, "frontUpper", 0.005, 0.5, errors))
                .unwrap_or([0.068, 0.048]),
            front_lower: lr
                .and_then(|o| o.get("frontLower"))
                .and_then(|v| parse_vec2(v, "frontLower", 0.005, 0.5, errors))
                .unwrap_or([0.046, 0.036]),
            hind_upper: lr
                .and_then(|o| o.get("hindUpper"))
                .and_then(|v| parse_vec2(v, "hindUpper", 0.005, 0.5, errors))
                .unwrap_or([0.095, 0.064]),
            hind_mid: lr
                .and_then(|o| o.get("hindMid"))
                .and_then(|v| parse_vec2(v, "hindMid", 0.005, 0.5, errors))
                .unwrap_or([0.058, 0.042]),
            hind_lower: lr
                .and_then(|o| o.get("hindLower"))
                .and_then(|v| parse_vec2(v, "hindLower", 0.005, 0.5, errors))
                .unwrap_or([0.04, 0.034]),
            paw: lr
                .and_then(|o| o.get("paw"))
                .and_then(|v| parse_vec3(v, "paw", 0.005, 0.5, errors))
                .unwrap_or([0.052, 0.032, 0.038]),
            paw_forward_offset: lr.and_then(|o| o.get_f64("pawForwardOffset")).unwrap_or(0.025),
            blend_k: lr.and_then(|o| o.get_f64("blendK")).unwrap_or(0.05),
            hide_on_nap: lr.and_then(|o| o.get_bool("hideOnNap")).unwrap_or(false),
        };
        Some(QuadrupedRigSpec {
            sockets: [(s0[0], s0[1]), (s1[0], s1[1]), (s2[0], s2[1]), (s3[0], s3[1])],
            front_root_offset: fro,
            hind_root_offset: hro,
            front_lengths: fl,
            front_min_mid_y: q.get_f64("frontMinMidY").unwrap_or(0.055),
            hind_lengths,
            gait,
            leg_radii,
            sit_front_x: q.get_f64("sitFrontX").unwrap_or(0.21),
            sit_hind_x: q.get_f64("sitHindX").unwrap_or(-0.03),
            nap_front_x: q.get_f64("napFrontX").unwrap_or(0.35),
            nap_hind_x: q.get_f64("napHindX").unwrap_or(-0.14),
            stretch_front_x: q.get_f64("stretchFrontX").unwrap_or(0.51),
            stretch_hind_x: q.get_f64("stretchHindX").unwrap_or(-0.34),
        })
    });

    let biped = rig.get("biped").map(|bp| {
        let wing = bp.get("wing").map(|w| WingSpec {
            root_offset: w
                .get("rootOffset")
                .and_then(|v| parse_vec3(v, "biped.wing.rootOffset", -2.0, 2.0, errors))
                .unwrap_or([0.0, 0.04, 0.16]),
            tip_offset: w
                .get("tipOffset")
                .and_then(|v| parse_vec3(v, "biped.wing.tipOffset", -2.0, 2.0, errors))
                .unwrap_or([-0.04, -0.22, 0.25]),
            ra: w.get_f64("ra").unwrap_or(0.048),
            rb: w.get_f64("rb").unwrap_or(0.02),
            flap_freq: w.get_f64("flapFreq").unwrap_or(6.5),
            flap_amp: w.get_f64("flapAmp").unwrap_or(0.22),
        });
        BipedRigSpec {
            stance_z: bp.get_f64("stanceZ").unwrap_or(0.1),
            hip_offset: bp
                .get("hipOffset")
                .and_then(|v| parse_vec2(v, "biped.hipOffset", -1.0, 1.0, errors))
                .unwrap_or([0.0, -0.05]),
            step_stride: bp.get_f64("stepStride").unwrap_or(0.24),
            step_lift: bp.get_f64("stepLift").unwrap_or(0.06),
            waddle_roll: bp.get_f64("waddleRoll").unwrap_or(0.14),
            leg_radii: bp
                .get("legRadii")
                .and_then(|v| parse_vec2(v, "biped.legRadii", 0.005, 0.3, errors))
                .unwrap_or([0.04, 0.028]),
            foot: bp
                .get("foot")
                .and_then(|v| parse_vec3(v, "biped.foot", 0.005, 0.5, errors))
                .unwrap_or([0.08, 0.025, 0.055]),
            foot_forward_offset: bp.get_f64("footForwardOffset").unwrap_or(0.03),
            blend_k: bp.get_f64("blendK").unwrap_or(0.032),
            hide_on_nap: bp.get_bool("hideOnNap").unwrap_or(false),
            wing,
        }
    });

    let swim = rig.get("swim").map(|sw| {
        let mut fins = Vec::new();
        if let Some(arr) = sw.get("fins").and_then(|v| v.as_array()) {
            for (idx, f) in arr.iter().enumerate() {
                let attach = f
                    .get_str("attach")
                    .and_then(JointName::from_str)
                    .unwrap_or(JointName::Chest);
                let a = f
                    .get("a")
                    .and_then(|v| parse_vec3(v, &format!("swim.fins[{idx}].a"), -2.0, 2.0, errors))
                    .unwrap_or([0.0, 0.0, 0.0]);
                let b = f
                    .get("b")
                    .and_then(|v| parse_vec3(v, &format!("swim.fins[{idx}].b"), -2.0, 2.0, errors))
                    .unwrap_or([0.0, 0.0, 0.0]);
                fins.push(SwimFinSpec {
                    attach,
                    a,
                    b,
                    ra: f.get_f64("ra").unwrap_or(0.04),
                    rb: f.get_f64("rb").unwrap_or(0.02),
                    mirror_z: f.get_bool("mirrorZ").unwrap_or(false),
                    wave_amp: f.get_f64("waveAmp").unwrap_or(0.0),
                });
            }
        }
        let depth_range = sw
            .get("depthRange")
            .and_then(|v| parse_vec2(v, "swim.depthRange", 0.05, 0.95, errors))
            .unwrap_or([0.22, 0.82]);
        SwimRigSpec {
            base_altitude: sw.get_f64("baseAltitude").unwrap_or(0.45),
            bob_amp: sw.get_f64("bobAmp").unwrap_or(0.08),
            bob_freq: sw.get_f64("bobFreq").unwrap_or(1.4),
            undulate_freq: sw.get_f64("undulateFreq").unwrap_or(4.2),
            undulate_amp: sw.get_f64("undulateAmp").unwrap_or(0.08),
            depth_min: depth_range[0].min(depth_range[1]),
            depth_max: depth_range[0].max(depth_range[1]),
            vertical_speed: sw.get_f64("verticalSpeed").unwrap_or(0.22).clamp(0.01, 2.0),
            pitch_gain: sw.get_f64("pitchGain").unwrap_or(2.1).clamp(0.0, 6.0),
            bank_gain: sw.get_f64("bankGain").unwrap_or(0.18).clamp(0.0, 2.0),
            fins,
        }
    });

    let hover = rig.get("hover").map(|hv| {
        let wing = hv.get("wing").map(|w| WingSpec {
            root_offset: w
                .get("rootOffset")
                .and_then(|v| parse_vec3(v, "hover.wing.rootOffset", -2.0, 2.0, errors))
                .unwrap_or([0.0, 0.04, 0.1]),
            tip_offset: w
                .get("tipOffset")
                .and_then(|v| parse_vec3(v, "hover.wing.tipOffset", -2.0, 2.0, errors))
                .unwrap_or([-0.14, 0.16, 0.28]),
            ra: w.get_f64("ra").unwrap_or(0.045),
            rb: w.get_f64("rb").unwrap_or(0.018),
            flap_freq: hv.get_f64("wingFlapFreq").unwrap_or(12.0),
            flap_amp: hv.get_f64("wingFlapAmp").unwrap_or(0.18),
        });
        let perch_legs = hv.get("perchLegs").map(|pl| PerchLegsSpec {
            stance_z: pl.get_f64("stanceZ").unwrap_or(0.06),
            hip_offset: pl
                .get("hipOffset")
                .and_then(|v| parse_vec2(v, "hover.perchLegs.hipOffset", -1.0, 1.0, errors))
                .unwrap_or([0.0, -0.04]),
            leg_radii: pl
                .get("legRadii")
                .and_then(|v| parse_vec2(v, "hover.perchLegs.legRadii", 0.005, 0.3, errors))
                .unwrap_or([0.02, 0.014]),
            foot: pl
                .get("foot")
                .and_then(|v| parse_vec3(v, "hover.perchLegs.foot", 0.005, 0.5, errors))
                .unwrap_or([0.04, 0.014, 0.03]),
        });
        let flight_range = hv
            .get("flightAltitudeRange")
            .and_then(|v| parse_vec2(v, "hover.flightAltitudeRange", 0.0, 0.9, errors))
            .unwrap_or([0.16, 0.44]);
        let folded_wing_tip = hv
            .get("foldedWingTip")
            .and_then(|v| parse_vec3(v, "hover.foldedWingTip", -2.0, 2.0, errors));
        HoverRigSpec {
            base_altitude: hv.get_f64("baseAltitude").unwrap_or(0.4),
            bob_amp: hv.get_f64("bobAmp").unwrap_or(0.08),
            bob_freq: hv.get_f64("bobFreq").unwrap_or(2.2),
            wing_flap_freq: hv.get_f64("wingFlapFreq").unwrap_or(12.0),
            wing_flap_amp: hv.get_f64("wingFlapAmp").unwrap_or(0.18),
            flight_min: flight_range[0].min(flight_range[1]),
            flight_max: flight_range[0].max(flight_range[1]),
            vertical_speed: hv.get_f64("verticalSpeed").unwrap_or(0.24).clamp(0.01, 2.0),
            glide_threshold: hv.get_f64("glideThreshold").unwrap_or(0.025).clamp(0.0, 1.0),
            pitch_gain: hv.get_f64("pitchGain").unwrap_or(1.15).clamp(0.0, 4.0),
            bank_gain: hv.get_f64("bankGain").unwrap_or(0.24).clamp(0.0, 2.0),
            can_perch: hv.get_bool("canPerch").unwrap_or(true),
            folded_wing_tip,
            glide_boost: hv.get_f64("glideBoost").unwrap_or(1.28).clamp(0.5, 3.0),
            wing,
            perch_legs,
        }
    });

    let parse_pose_target = |pv: &JsonValue, prefix: &str, errs: &mut Vec<String>| -> PoseTargetSpec {
        PoseTargetSpec {
            hip: pv.get("hip").and_then(|v| parse_vec2(v, &format!("{prefix}.hip"), -2.0, 2.0, errs)),
            chest: pv.get("chest").and_then(|v| parse_vec2(v, &format!("{prefix}.chest"), -2.0, 2.0, errs)),
            head: pv.get("head").and_then(|v| parse_vec2(v, &format!("{prefix}.head"), -2.0, 3.0, errs)),
            head_pitch: pv.get_f64("headPitch"),
            bob_freq: pv.get_f64("bobFreq"),
            bob_amp: pv.get_f64("bobAmp").unwrap_or(0.01),
        }
    };

    let aquatic = rig.get("aquatic").map(|aq| {
        let swim_speed = aq
            .get("swimSpeed")
            .and_then(|v| parse_vec2(v, "animal.rig.aquatic.swimSpeed", 0.1, 6.0, errors))
            .unwrap_or([1.2, 1.75]);
        let swim_pose = aq
            .get("swimPose")
            .map(|pv| parse_pose_target(pv, "animal.rig.aquatic.swimPose", errors));
        AquaticModeSpec {
            swim_speed: [swim_speed[0].min(swim_speed[1]), swim_speed[0].max(swim_speed[1])],
            swim_zoomies_speed: aq.get_f64("swimZoomiesSpeed").unwrap_or(2.35).clamp(0.1, 8.0),
            vertical_speed: aq.get_f64("verticalSpeed").unwrap_or(0.26).clamp(0.01, 2.0),
            pitch_gain: aq.get_f64("pitchGain").unwrap_or(1.6).clamp(0.0, 6.0),
            bank_gain: aq.get_f64("bankGain").unwrap_or(0.22).clamp(0.0, 2.0),
            swim_pose,
            wing_stroke_freq: aq.get_f64("wingStrokeFreq").unwrap_or(6.4).clamp(0.5, 24.0),
            wing_stroke_amp: aq.get_f64("wingStrokeAmp").unwrap_or(0.3).clamp(0.0, 1.0),
            undulate_freq: aq.get_f64("undulateFreq").unwrap_or(4.4).clamp(0.5, 24.0),
            undulate_amp: aq.get_f64("undulateAmp").unwrap_or(0.038).clamp(0.0, 0.4),
            trail_legs: aq.get_bool("trailLegs").unwrap_or(true),
            prefer_water: aq.get_f64("preferWater").unwrap_or(0.5).clamp(0.0, 1.0),
        }
    });

    let mut poses = HashMap::new();
    if let Some(p_entries) = rig.get("poses").and_then(|v| v.as_object()) {
        for (name, pv) in p_entries {
            poses.insert(
                name.clone(),
                parse_pose_target(pv, &format!("poses.{name}"), errors),
            );
        }
    }

    RigSpec {
        paw_y,
        spine,
        quadruped,
        biped,
        swim,
        hover,
        aquatic,
        poses,
    }
}

fn parse_single_part(
    pv: &JsonValue,
    path: &str,
    errors: &mut Vec<String>,
) -> Option<SdfPartSpec> {
    if pv.as_object().is_none() {
        errors.push(format!("{path}: expected object"));
        return None;
    }
    let space = match pv.get_str("space") {
        Some("body") => PartSpace::Body,
        Some("head") => PartSpace::Head,
        Some("ear") => PartSpace::Ear,
        _ => {
            errors.push(format!("{path}.space: invalid"));
            PartSpace::Body
        }
    };
    let shape = match pv.get_str("shape") {
        Some("round_cone") => PartShape::RoundCone,
        Some("capsule") => PartShape::Capsule,
        Some("ellipsoid") => PartShape::Ellipsoid,
        Some("sphere") => PartShape::Sphere,
        _ => {
            errors.push(format!("{path}.shape: invalid"));
            PartShape::Ellipsoid
        }
    };
    let op = match pv.get_str("op") {
        Some("smin") => PartOp::Smin,
        Some("union") => PartOp::Union,
        _ => {
            errors.push(format!("{path}.op: invalid"));
            PartOp::Union
        }
    };
    let when = match pv.get_str("when") {
        Some("tongue") => PartWhen::Tongue,
        Some("not_nap") => PartWhen::NotNap,
        _ => PartWhen::Always,
    };
    let carve = pv.get("carve").map(|cv| {
        let is_sphere = cv.get_str("shape") == Some("sphere");
        let center = cv
            .get("center")
            .and_then(|v| parse_vec3(v, &format!("{path}.carve.center"), -2.0, 2.0, errors))
            .unwrap_or([0.0, 0.0, 0.0]);
        let radii = cv
            .get("radii")
            .and_then(|v| parse_vec3(v, &format!("{path}.carve.radii"), 0.001, 2.0, errors))
            .unwrap_or([0.03, 0.06, 0.03]);
        let radius = cv.get_f64("radius").unwrap_or(0.03);
        SdfCarveSpec {
            is_sphere,
            center,
            radii,
            radius,
        }
    });
    Some(SdfPartSpec {
        id: pv.get_str("id").unwrap_or("part").to_string(),
        space,
        shape,
        op,
        k: pv.get_f64("k").unwrap_or(0.05),
        mirror_z: pv.get_bool("mirrorZ").unwrap_or(false),
        when,
        a: pv.get("a").and_then(|v| parse_body_point(v, &format!("{path}.a"), errors)),
        b: pv.get("b").and_then(|v| parse_body_point(v, &format!("{path}.b"), errors)),
        dynamic_b: pv
            .get("dynamicB")
            .and_then(|v| parse_vec3(v, &format!("{path}.dynamicB"), -2.0, 2.0, errors)),
        ra: pv.get_f64("ra"),
        rb: pv.get_f64("rb"),
        r: pv.get_f64("r"),
        center: pv
            .get("center")
            .and_then(|v| parse_body_point(v, &format!("{path}.center"), errors)),
        radii: pv
            .get("radii")
            .and_then(|v| parse_vec3(v, &format!("{path}.radii"), 0.001, 2.0, errors)),
        radius: pv.get_f64("radius"),
        scale: pv
            .get("scale")
            .and_then(|v| parse_vec3(v, &format!("{path}.scale"), 0.1, 5.0, errors)),
        pivot: pv
            .get("pivot")
            .and_then(|v| parse_vec3(v, &format!("{path}.pivot"), -2.0, 2.0, errors)),
        carve,
    })
}

fn parse_parts(parts_opt: Option<&JsonValue>, errors: &mut Vec<String>) -> Vec<SdfPartSpec> {
    let Some(arr) = parts_opt.and_then(|v| v.as_array()) else {
        errors.push("animal.geometry.parts: required array".to_string());
        return Vec::new();
    };
    if arr.is_empty() || arr.len() > 64 {
        errors.push("animal.geometry.parts: must have 1..64 items".to_string());
    }
    let mut out = Vec::with_capacity(arr.len());
    for (i, pv) in arr.iter().enumerate() {
        if let Some(p) = parse_single_part(pv, &format!("animal.geometry.parts[{i}]"), errors) {
            out.push(p);
        }
    }
    out
}

fn parse_tail(tail_opt: Option<&JsonValue>, _errors: &mut Vec<String>) -> TailSpec {
    let mut t = TailSpec::default();
    let Some(tv) = tail_opt.filter(|v| v.as_object().is_some()) else {
        return t;
    };
    t.kind = match tv.get_str("kind") {
        Some("curled") => TailKind::Curled,
        Some("s_curve") => TailKind::SCurve,
        Some("fan_fin") => TailKind::FanFin,
        Some("plume") => TailKind::Plume,
        Some("stub") => TailKind::Stub,
        _ => TailKind::None,
    };
    if let Some(v) = tv.get_f64("segments") { t.segments = (v as usize).clamp(1, 16); }
    if let Some(v) = tv.get_f64("radiusStart") { t.radius_start = v; }
    if let Some(v) = tv.get_f64("radiusEnd") { t.radius_end = v; }
    if let Some(v) = tv.get_f64("blendK") { t.blend_k = v; }
    if let Some(v) = tv.get_f64("curlRadiusX") { t.curl_radius_x = v; }
    if let Some(v) = tv.get_f64("curlRadiusY") { t.curl_radius_y = v; }
    if let Some(v) = tv.get_f64("centerOffsetX") { t.center_offset_x = v; }
    if let Some(v) = tv.get_f64("centerOffsetY") { t.center_offset_y = v; }
    if let Some(v) = tv.get_f64("startAngle") { t.start_angle = v; }
    if let Some(v) = tv.get_f64("sweepAngle") { t.sweep_angle = v; }
    if let Some(v) = tv.get_f64("shrinkRate") { t.shrink_rate = v; }
    if let Some(v) = tv.get_f64("napCurl") { t.nap_curl = v; }
    if let Some(v) = tv.get_f64("basePitch") { t.base_pitch = v; }
    if let Some(v) = tv.get_f64("wagZAmp") { t.wag_z_amp = v; }
    if let Some(v) = tv.get_f64("wagZBias") { t.wag_z_bias = v; }
    if let Some(v) = tv.get_f64("boundR2") { t.bound_r2 = v; }
    if let Some(v) = tv.get_f64("baseLift") { t.base_lift = v; }
    if let Some(v) = tv.get_bool("napFloorCurl") { t.nap_floor_curl = Some(v); }
    if let Some(v) = tv.get_f64("length") { t.length = Some(v); }
    if let Some(v) = tv.get_f64("spreadY") { t.spread_y = v; }
    if let Some(v) = tv.get_f64("fanRays") { t.fan_rays = (v as usize).clamp(2, 6); }
    if let Some(v) = tv.get_f64("archHeight") { t.arch_height = Some(v); }
    if let Some(v) = tv.get_f64("swayAmp") { t.sway_amp = v; }
    t
}

fn parse_materials(
    mat_opt: Option<&JsonValue>,
    errors: &mut Vec<String>,
) -> (Vec<MaterialSlotSpec>, FaceMaterialsSpec, Vec<MarkingRuleSpec>) {
    let mut slots = Vec::new();
    let mut slot_names = HashSet::new();
    let mut face = FaceMaterialsSpec::default();
    let mut markings = Vec::new();

    let Some(mat) = mat_opt.filter(|v| v.as_object().is_some()) else {
        errors.push("animal.materials: required object".to_string());
        return (slots, face, markings);
    };

    if let Some(arr) = mat.get("slots").and_then(|v| v.as_array()) {
        if arr.len() < 2 || arr.len() > 16 {
            errors.push("animal.materials.slots: must have 2..16 slots".to_string());
        }
        for (i, sv) in arr.iter().enumerate() {
            let name = sv.get_str("name").unwrap_or("").to_string();
            if !is_valid_slot(&name) {
                errors.push(format!("animal.materials.slots[{i}].name: invalid slot name"));
            } else {
                slot_names.insert(name.clone());
            }
            slots.push(MaterialSlotSpec {
                name,
                is_primary: sv.get_bool("isPrimary").unwrap_or(false),
                is_ink: sv.get_bool("isInk").unwrap_or(false),
                tonal_dark: sv.get_f64("tonalDark").unwrap_or(0.12),
                tonal_light: sv.get_f64("tonalLight").unwrap_or(-0.1),
            });
        }
        if !slot_names.contains("primary") {
            errors.push("animal.materials.slots: must include \"primary\"".to_string());
        }
    } else {
        errors.push("animal.materials.slots: required array".to_string());
    }

    if let Some(fv) = mat.get("face") {
        face = parse_face_spec(fv, errors);
    }

    if let Some(m_arr) = mat.get("markings").and_then(|v| v.as_array()) {
        if m_arr.len() > 64 {
            errors.push("animal.materials.markings: max 64 rules".to_string());
        }
        for (i, mv) in m_arr.iter().enumerate() {
            let material = mv.get_str("material").unwrap_or("").to_string();
            if !slot_names.contains(&material) {
                errors.push(format!("animal.materials.markings[{i}].material: references unknown slot"));
                continue;
            }
            let variants = mv.get("variants").and_then(|v| v.as_array()).map(|a| {
                a.iter()
                    .filter_map(|item| item.as_str().map(|s| s.to_string()))
                    .collect()
            });
            let kind_opt = match mv.get_str("kind") {
                Some("head_plane") => Some(MarkingRuleKind::HeadPlane {
                    min_x: mv.get_f64("minX"),
                    max_x: mv.get_f64("maxX"),
                    y_cut: mv.get_f64("yCut").unwrap_or(0.0),
                    y_slope: mv.get_f64("ySlope").unwrap_or(0.0),
                    x_ref: mv.get_f64("xRef").unwrap_or(0.0),
                    below: mv.get_bool("below").unwrap_or(true),
                }),
                Some("head_region") => Some(MarkingRuleKind::HeadRegion {
                    min_x: mv.get_f64("minX"),
                    max_x: mv.get_f64("maxX"),
                    min_y: mv.get_f64("minY"),
                    max_y: mv.get_f64("maxY"),
                    min_z: mv.get_f64("minZ"),
                    max_z: mv.get_f64("maxZ"),
                    abs_z: mv.get_bool("absZ").unwrap_or(false),
                }),
                Some("paws") => Some(MarkingRuleKind::Paws {
                    max_y: mv.get_f64("maxY").unwrap_or(0.14),
                    max_nap: mv.get_f64("maxNap").unwrap_or(0.6),
                }),
                Some("chest_front") => Some(MarkingRuleKind::ChestFront {
                    chest_x_offset: mv.get_f64("chestXOffset").unwrap_or(0.03),
                    head_y_margin: mv.get_f64("headYMargin").unwrap_or(0.04),
                    min_y: mv.get_f64("minY").unwrap_or(0.1),
                }),
                Some("belly") => Some(MarkingRuleKind::Belly {
                    hip_x_margin: mv.get_f64("hipXMargin").unwrap_or(-0.04),
                    chest_x_margin: mv.get_f64("chestXMargin").unwrap_or(0.1),
                    below_spine: mv.get_f64("belowSpine").unwrap_or(0.055),
                }),
                Some("tail_outer") => Some(MarkingRuleKind::TailOuter {
                    min_base_dist: mv.get_f64("minBaseDist").unwrap_or(0.14),
                    outer_radius_scale: mv.get_f64("outerRadiusScale").unwrap_or(0.14),
                }),
                Some("tail_segment") => Some(MarkingRuleKind::TailSegment {
                    min_t: mv.get_f64("minT").unwrap_or(0.0).clamp(0.0, 1.0),
                    max_t: mv.get_f64("maxT").unwrap_or(1.0).clamp(0.0, 1.0),
                    surface_margin: mv.get_f64("surfaceMargin").unwrap_or(0.026).clamp(0.005, 0.2),
                }),
                Some("stripe_sin") => Some(MarkingRuleKind::StripeSin {
                    space_head: mv.get_str("space") == Some("head"),
                    freq_x: mv.get_f64("freqX").unwrap_or(0.0),
                    freq_y: mv.get_f64("freqY").unwrap_or(0.0),
                    freq_z: mv.get_f64("freqZ").unwrap_or(0.0),
                    abs_z: mv.get_bool("absZ").unwrap_or(false),
                    phase: mv.get_f64("phase").unwrap_or(0.0),
                    threshold: mv.get_f64("threshold").unwrap_or(0.4),
                    min_x: mv.get_f64("minX"),
                    max_x: mv.get_f64("maxX"),
                    min_y: mv.get_f64("minY"),
                    max_y: mv.get_f64("maxY"),
                }),
                Some("sphere_patch") => {
                    let joint = mv
                        .get_str("joint")
                        .and_then(JointName::from_str)
                        .unwrap_or(JointName::Waist);
                    let offset = mv
                        .get("offset")
                        .and_then(|v| parse_vec3(v, &format!("markings[{i}].offset"), -2.0, 2.0, errors))
                        .unwrap_or([0.0, 0.0, 0.0]);
                    Some(MarkingRuleKind::SpherePatch {
                        joint,
                        offset,
                        radius: mv.get_f64("radius").unwrap_or(0.12),
                        ignore_z: mv.get_bool("ignoreZ").unwrap_or(false),
                    })
                }
                Some("ellipsoid_region") => {
                    let center = mv
                        .get("center")
                        .and_then(|v| parse_vec3(v, &format!("markings[{i}].center"), -2.0, 2.0, errors))
                        .unwrap_or([0.0, 0.0, 0.0]);
                    let radii = mv
                        .get("radii")
                        .and_then(|v| parse_vec3(v, &format!("markings[{i}].radii"), 0.001, 2.0, errors))
                        .unwrap_or([0.1, 0.1, 0.1]);
                    Some(MarkingRuleKind::EllipsoidRegion {
                        space_head: mv.get_str("space") == Some("head"),
                        joint: mv.get_str("joint").and_then(JointName::from_str),
                        center,
                        radii,
                        mirror_z: mv.get_bool("mirrorZ").unwrap_or(false),
                    })
                }
                _ => {
                    errors.push(format!("animal.materials.markings[{i}].kind: unknown rule kind"));
                    None
                }
            };
            if let Some(kind) = kind_opt {
                markings.push(MarkingRuleSpec {
                    variants,
                    material,
                    kind,
                });
            }
        }
    }

    (slots, face, markings)
}

fn parse_face_spec(fv: &JsonValue, errors: &mut Vec<String>) -> FaceMaterialsSpec {
    let mut face = FaceMaterialsSpec::default();
    if let Some(nv) = fv.get("nose") {
        if let (Some(c), Some(r)) = (
            nv.get("center").and_then(|v| parse_vec3(v, "face.nose.center", -2.0, 2.0, errors)),
            nv.get("radii").and_then(|v| parse_vec3(v, "face.nose.radii", 0.001, 1.0, errors)),
        ) {
            face.nose = Some(NoseSpec {
                material: nv.get_str("material").unwrap_or("ink").to_string(),
                center: c,
                radii: r,
            });
        }
    }
    if let Some(ev) = fv.get("eyes") {
        if let (Some(c), Some(r)) = (
            ev.get("center").and_then(|v| parse_vec3(v, "face.eyes.center", -2.0, 2.0, errors)),
            ev.get("radii").and_then(|v| parse_vec3(v, "face.eyes.radii", 0.001, 1.0, errors)),
        ) {
            let iris = ev.get("iris").and_then(|iv| {
                Some(IrisSpec {
                    material: iv.get_str("material").unwrap_or("ink").to_string(),
                    center: iv.get("center").and_then(|v| parse_vec3(v, "face.eyes.iris.center", -2.0, 2.0, errors))?,
                    radii: iv.get("radii").and_then(|v| parse_vec3(v, "face.eyes.iris.radii", 0.001, 1.0, errors))?,
                })
            });
            let happy_arch = ev.get("happyArch").map(|ha| HappyArchSpec {
                x: ha.get_f64("x").unwrap_or(0.1),
                y: ha.get_f64("y").unwrap_or(0.02),
                curve: ha.get_f64("curve").unwrap_or(9.0),
                half_w: ha.get_f64("halfW").unwrap_or(0.04),
                thick: ha.get_f64("thick").unwrap_or(0.015),
                min_z: ha.get_f64("minZ").unwrap_or(0.04),
                material: ha.get_str("material").map(|s| s.to_string()),
            });
            let closed_line = ev.get("closedLine").map(|cl| ClosedLineSpec {
                x: cl.get_f64("x").unwrap_or(0.1),
                y: cl.get_f64("y").unwrap_or(0.015),
                half_w: cl.get_f64("halfW").unwrap_or(0.04),
                thick: cl.get_f64("thick").unwrap_or(0.014),
                min_z: cl.get_f64("minZ").unwrap_or(0.04),
                material: cl.get_str("material").map(|s| s.to_string()),
            });
            face.eyes = Some(EyesSpec {
                material: ev.get_str("material").unwrap_or("ink").to_string(),
                center: c,
                radii: r,
                iris,
                happy_arch,
                closed_line,
            });
        }
    }
    if let Some(mv) = fv.get("mouth") {
        let x_range = mv
            .get("xRange")
            .and_then(|v| parse_vec2(v, "face.mouth.xRange", -2.0, 2.0, errors))
            .unwrap_or([0.1, 0.22]);
        let z_range = mv
            .get("zRange")
            .and_then(|v| parse_vec2(v, "face.mouth.zRange", -2.0, 2.0, errors))
            .unwrap_or([0.02, 1.0]);
        face.mouth = Some(MouthSpec {
            material: mv.get_str("material").map(|s| s.to_string()),
            x_range,
            y_base: mv.get_f64("yBase").unwrap_or(0.06),
            slope: mv.get_f64("slope").unwrap_or(0.0),
            x_ref: mv.get_f64("xRef").unwrap_or(0.0),
            thick: mv.get_f64("thick").unwrap_or(0.012),
            z_range,
        });
    }
    if let Some(bv) = fv.get("brow") {
        if let Some(c) = bv.get("center").and_then(|v| parse_vec3(v, "face.brow.center", -2.0, 2.0, errors)) {
            let mut overrides = HashMap::new();
            if let Some(ov_entries) = bv.get("radiusOverrides").and_then(|v| v.as_object()) {
                for (k, v) in ov_entries {
                    if let Some(n) = v.as_f64() {
                        overrides.insert(k.clone(), n);
                    }
                }
            }
            face.brow = Some(BrowSpec {
                material: bv.get_str("material").unwrap_or("brow").to_string(),
                center: c,
                radius: bv.get_f64("radius").unwrap_or(0.024),
                radius_overrides: overrides,
                y_scale: bv.get_f64("yScale").unwrap_or(0.72),
            });
        }
    }
    if let Some(eiv) = fv.get("earInner") {
        if let Some(piv) = eiv.get("pivot").and_then(|v| parse_vec3(v, "face.earInner.pivot", -2.0, 2.0, errors)) {
            let y_range = eiv
                .get("yRange")
                .and_then(|v| parse_vec2(v, "face.earInner.yRange", -2.0, 2.0, errors))
                .unwrap_or([0.01, 0.13]);
            face.ear_inner = Some(EarInnerSpec {
                material: eiv.get_str("material").unwrap_or("earInner").to_string(),
                pivot: piv,
                y_range,
                min_x: eiv.get_f64("minX").unwrap_or(0.0),
                max_abs_z: eiv.get_f64("maxAbsZ").unwrap_or(0.045),
            });
        }
    }
    face
}

fn parse_variants(
    var_opt: Option<&JsonValue>,
    default_variant: &str,
    errors: &mut Vec<String>,
) -> (HashMap<String, VariantSpec>, Vec<String>) {
    let mut map = HashMap::new();
    let mut order = Vec::new();
    let Some(entries) = var_opt.and_then(|v| v.as_object()) else {
        errors.push("animal.variants: required non-empty object".to_string());
        return (map, order);
    };
    if entries.is_empty() {
        errors.push("animal.variants: required non-empty map".to_string());
        return (map, order);
    }
    for (vid, vobj) in entries {
        if !is_valid_id(vid) {
            errors.push(format!("animal.variants.{vid}: invalid variant ID"));
        }
        let label = vobj.get("label");
        let label_en = label
            .and_then(|l| l.get_str("en"))
            .unwrap_or(vid)
            .to_string();
        let label_ja = label.and_then(|l| l.get_str("ja")).map(|s| s.to_string());

        let mut palettes = HashMap::new();
        let Some(pobj) = vobj.get("palettes").and_then(|p| p.as_object()) else {
            errors.push(format!("animal.variants.{vid}.palettes: required object"));
            continue;
        };
        let mut has_day = false;
        for (tname, tval) in pobj {
            if tname == "day" {
                has_day = true;
            }
            let Some(t_entries) = tval.as_object() else {
                errors.push(format!("animal.variants.{vid}.palettes.{tname}: expected object"));
                continue;
            };
            let mut pal_map = HashMap::new();
            for (slot, rgb_v) in t_entries {
                if let Some(rgb) = parse_rgb(rgb_v, &format!("variants.{vid}.palettes.{tname}.{slot}"), errors) {
                    pal_map.insert(slot.clone(), rgb);
                }
            }
            palettes.insert(tname.clone(), pal_map);
        }
        if !has_day {
            errors.push(format!("animal.variants.{vid}.palettes.day: required object"));
        } else if !palettes.get("day").is_some_and(|d| d.contains_key("primary")) {
            errors.push(format!("animal.variants.{vid}.palettes.day.primary: required"));
        }

        let size_scale = opt_num(vobj, "sizeScale", &format!("animal.variants.{vid}"), 0.3, 2.5, errors)
            .unwrap_or(1.0);
        let mut part_overrides = HashMap::new();
        if let Some(pov) = vobj.get("partOverrides").and_then(|x| x.as_object()) {
            for (pid, po) in pov {
                let prefix = format!("variants.{vid}.partOverrides.{pid}");
                part_overrides.insert(
                    pid.clone(),
                    VariantPartOverride {
                        hidden: po.get_bool("hidden").unwrap_or(false),
                        a: po.get("a").and_then(|v| parse_body_point(v, &format!("{prefix}.a"), errors)),
                        b: po.get("b").and_then(|v| parse_body_point(v, &format!("{prefix}.b"), errors)),
                        ra: po.get_f64("ra"),
                        rb: po.get_f64("rb"),
                        r: po.get_f64("r"),
                        center: po.get("center").and_then(|v| parse_body_point(v, &format!("{prefix}.center"), errors)),
                        radii: po.get("radii").and_then(|v| parse_vec3(v, &format!("{prefix}.radii"), 0.001, 2.0, errors)),
                        radius: po.get_f64("radius"),
                        scale: po.get("scale").and_then(|v| parse_vec3(v, &format!("{prefix}.scale"), 0.1, 5.0, errors)),
                        pivot: po.get("pivot").and_then(|v| parse_vec3(v, &format!("{prefix}.pivot"), -2.0, 2.0, errors)),
                        k: po.get_f64("k"),
                    },
                );
            }
        }
        let mut extra_parts = Vec::new();
        if let Some(ep_arr) = vobj.get("extraParts").and_then(|x| x.as_array()) {
            for (ei, epv) in ep_arr.iter().enumerate() {
                if let Some(p) = parse_single_part(epv, &format!("variants.{vid}.extraParts[{ei}]"), errors) {
                    extra_parts.push(p);
                }
            }
        }
        let face_overrides = vobj.get("faceOverrides").map(|fv| parse_face_spec(fv, errors));
        let tail_override = vobj.get("tailOverride").map(|tv| {
            let kind = tv.get_str("kind").map(|s| match s {
                "curled" => TailKind::Curled,
                "s_curve" => TailKind::SCurve,
                "fan_fin" => TailKind::FanFin,
                "plume" => TailKind::Plume,
                "stub" => TailKind::Stub,
                _ => TailKind::None,
            });
            TailOverrideSpec {
                kind,
                segments: tv.get_f64("segments").map(|n| (n as usize).clamp(1, 16)),
                radius_start: tv.get_f64("radiusStart"),
                radius_end: tv.get_f64("radiusEnd"),
                blend_k: tv.get_f64("blendK"),
                base_pitch: tv.get_f64("basePitch"),
                base_lift: tv.get_f64("baseLift"),
                nap_floor_curl: tv.get_bool("napFloorCurl"),
                nap_curl: tv.get_f64("napCurl"),
                length: tv.get_f64("length"),
                sway_amp: tv.get_f64("swayAmp"),
            }
        });

        order.push(vid.clone());
        map.insert(
            vid.clone(),
            VariantSpec {
                label_en,
                label_ja,
                palettes,
                size_scale,
                part_overrides,
                extra_parts,
                face_overrides,
                tail_override,
            },
        );
    }
    if !default_variant.is_empty() && !map.contains_key(default_variant) {
        errors.push(format!(
            "animal.defaultVariant: \"{default_variant}\" not present in variants"
        ));
    }
    (map, order)
}

fn parse_behavior(beh_opt: Option<&JsonValue>) -> BehaviorSpec {
    let mut b = BehaviorSpec::default();
    let Some(bv) = beh_opt.filter(|v| v.as_object().is_some()) else {
        return b;
    };
    if let Some(s) = bv.get_str("default") {
        b.default_behavior = s.to_string();
    }
    if let Some(arr) = bv.get("supported").and_then(|v| v.as_array()) {
        let items: Vec<String> = arr.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
        if !items.is_empty() {
            b.supported = items;
        }
    }
    if let Some(arr) = bv.get("cruiseSpeed").and_then(|v| v.as_array()) {
        if arr.len() == 2 {
            if let (Some(lo), Some(hi)) = (arr[0].as_f64(), arr[1].as_f64()) {
                b.cruise_min = lo;
                b.cruise_max = hi;
            }
        }
    }
    if let Some(v) = bv.get_f64("zoomiesSpeed") {
        b.zoomies_speed = v;
    }
    if let Some(v) = bv.get_f64("paceVariation") {
        b.pace_variation = v.clamp(0.0, 0.8);
    }
    if let Some(v) = bv.get_f64("burstChance") {
        b.burst_chance = v.clamp(0.0, 0.9);
    }
    if let Some(v) = bv.get_f64("minTurnRadius") {
        b.min_turn_radius = v;
    }
    if let Some(v) = bv.get_bool("canPerch") {
        b.can_perch = v;
    }
    if let Some(v) = bv.get_f64("perchChance") {
        b.perch_chance = v.clamp(0.0, 1.0);
    }
    if let Some(v) = bv.get_f64("maxPerchLift") {
        b.max_perch_lift = v.clamp(0.0, 0.8);
    }
    if let Some(s) = bv.get_str("ballReaction") {
        b.ball_reaction = match s {
            "fetch" => BallReaction::Fetch,
            "bat" => BallReaction::Bat,
            "flee" => BallReaction::Flee,
            "ignore" => BallReaction::Ignore,
            _ => BallReaction::Curious,
        };
    }
    if let Some(arr) = bv.get("petGlyphs").and_then(|v| v.as_array()) {
        let chars: Vec<char> = arr
            .iter()
            .filter_map(|v| v.as_str()?.chars().next())
            .collect();
        if !chars.is_empty() {
            b.pet_glyphs = chars;
        }
    }
    if let Some(ch) = bv.get_str("voiceGlyph").and_then(|s| s.chars().next()) {
        b.voice_glyph = ch;
    }
    if let Some(ch) = bv.get_str("sleepGlyph").and_then(|s| s.chars().next()) {
        b.sleep_glyph = ch;
    }
    if let Some(dw) = bv.get("dayWeights").and_then(|v| v.as_object()) {
        for (phase, weights_v) in dw {
            if let Some(w_entries) = weights_v.as_object() {
                let list: Vec<(String, f64)> = w_entries
                    .iter()
                    .filter_map(|(k, v)| v.as_f64().map(|w| (k.clone(), w)))
                    .collect();
                b.day_weights.insert(phase.clone(), list);
            }
        }
    }
    b
}

// =========================================================================
// BackgroundSpecV1
// =========================================================================

#[derive(Clone, Debug)]
pub struct BackgroundSpaceSpec {
    pub kind: String,
    pub horizon_y: f64,
    pub floor_bottom_y: f64,
    pub persp_pow: f64,
    pub scale_min: f64,
    pub scale_max: f64,
    pub water: Option<WaterZone>,
    pub perches: Vec<StagePerch>,
}

#[derive(Clone, Debug)]
pub struct AstronomySpec {
    pub enabled: bool,
    pub default_lat: f64,
    pub default_lon: f64,
    pub default_tz_offset_min: f64,
    pub location_label: String,
}

impl Default for AstronomySpec {
    fn default() -> Self {
        Self {
            enabled: false,
            default_lat: 35.6762,
            default_lon: 139.6503,
            default_tz_offset_min: 540.0,
            location_label: "Tokyo".to_string(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct WeatherSpec {
    pub enabled: bool,
    pub default_mode: String,
}

#[derive(Clone, Debug)]
pub struct BackgroundThemeColorsSpec {
    pub is_dark: bool,
    pub background: String,
    pub background_rgb: Rgb,
    pub sky_top: Option<Rgb>,
    pub sky_mid: Option<Rgb>,
    pub sky_horizon: Option<Rgb>,
    pub light_dir: Option<[f64; 3]>,
    pub rim_color: Option<Rgb>,
    pub rim_strength: Option<f64>,
    pub mono_ink: Rgb,
    pub mono_mid: Option<Rgb>,
    pub mono_muted: Option<Rgb>,
    pub mono_accent: Option<Rgb>,
    pub cloud_light: Option<Rgb>,
    pub cloud_shade: Option<Rgb>,
    pub celestial: Option<Rgb>,
    pub celestial_glow: Option<Rgb>,
    pub accent_far: Option<Rgb>,
    pub accent_near: Option<Rgb>,
    pub ground: Option<Rgb>,
    pub mote: Option<Rgb>,
    pub shadow: Option<Rgb>,
    pub ball: Option<Rgb>,
}

#[derive(Clone, Copy, Debug)]
pub struct HillCurveSpec {
    pub base: f64,
    pub amp1: f64,
    pub freq1: f64,
    pub phase1: f64,
    pub amp2: f64,
    pub freq2: f64,
    pub phase2: f64,
}

#[derive(Clone, Debug)]
pub struct SeaweedStrandSpec {
    pub x: f64,
    pub height: f64,
    pub sway_freq: f64,
    pub sway_amp: f64,
    pub phase: Option<f64>,
    pub glyphs: [char; 2],
    pub z: Option<f64>,
    pub foreground: bool,
    pub depth: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct RoomWindowSpec {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub mullions: bool,
    pub show_sky: bool,
}

#[derive(Clone, Debug)]
pub struct AsciiPropItemSpec {
    pub x: f64,
    pub y: f64,
    pub anchor: String,
    pub lines: Vec<String>,
    pub color_slot: String,
    pub depth: f64,
    pub z: Option<f64>,
    pub foreground: bool,
    pub themes: Option<Vec<String>>,
}

#[derive(Clone, Debug)]
pub enum BackgroundLayerSpec {
    SkyGradient {
        use_time_curves: bool,
        density_top: f64,
        density_bottom: f64,
    },
    Stars {
        count: usize,
        shooting_star: bool,
        themes: Option<Vec<String>>,
    },
    Celestial {
        sun: bool,
        moon: bool,
        fixed_sun: Option<[f64; 2]>,
        fixed_moon: Option<[f64; 2]>,
    },
    Clouds {
        stretch: Option<f64>,
        threshold_offset: f64,
    },
    Hills {
        far: HillCurveSpec,
        near: Option<HillCurveSpec>,
        crest_glyphs: [char; 2],
        fill_far: char,
        fill_near: [char; 2],
    },
    WaterSurface {
        surface_y: f64,
        wave_amp: f64,
        wave_freq: f64,
        caustic_rays: bool,
        ray_count: usize,
        color_slot: String,
    },
    TankFrame {
        hood_height_y: f64,
        wall_bottom_y: Option<f64>,
        rock_silhouette: bool,
        caustic_rays: bool,
        caustic_bed: bool,
        ray_count: usize,
        glass_sheen: bool,
    },
    Shoreline {
        foam_glyphs: [char; 2],
        caustic_bed: bool,
        bank_slope_rows: usize,
        ripples: bool,
    },
    Seaweed {
        strands: Vec<SeaweedStrandSpec>,
        color_slot: String,
    },
    RoomFrame {
        wall_bottom_y: Option<f64>,
        floor_pattern: String,
        window: Option<RoomWindowSpec>,
    },
    GroundScatter {
        density_far: f64,
        density_near: f64,
        glyphs: Vec<char>,
        accent_glyph: char,
        accent_chance: f64,
        color_slot: String,
    },
    HorizonLine {
        glyph: char,
        step: usize,
        color_slot: String,
    },
    Motes {
        count: usize,
        glyphs: Vec<char>,
        themes: Option<Vec<String>>,
        y_range: [f64; 2],
        drift: String,
        speed: f64,
        color_slot: String,
    },
    Precipitation,
    AsciiProps {
        items: Vec<AsciiPropItemSpec>,
    },
}

#[derive(Clone, Debug)]
pub struct BackgroundSpecV1 {
    pub id: String,
    pub label_en: String,
    pub label_ja: Option<String>,
    pub space: BackgroundSpaceSpec,
    pub astronomy: AstronomySpec,
    pub weather: WeatherSpec,
    pub default_theme: Option<String>,
    pub themes: HashMap<String, BackgroundThemeColorsSpec>,
    pub layers: Vec<BackgroundLayerSpec>,
}

impl BackgroundSpecV1 {
    pub fn display_label(&self) -> String {
        match &self.label_ja {
            Some(ja) => format!("{} / {}", self.label_en, ja),
            None => self.label_en.clone(),
        }
    }
}

pub fn parse_background_spec(raw: &JsonValue) -> Result<BackgroundSpecV1, String> {
    let mut errors = Vec::new();
    scan_safety(raw, "background", 0, &mut errors);
    if raw.as_object().is_none() {
        return Err("background: root must be a JSON object".to_string());
    }
    if raw.get_f64("schemaVersion") != Some(1.0) {
        errors.push("background.schemaVersion: must be 1".to_string());
    }
    let id = raw.get_str("id").unwrap_or("").to_string();
    if !is_valid_id(&id) {
        errors.push("background.id: must match ^[a-z0-9][a-z0-9_-]{0,31}$".to_string());
    }
    let (label_en, label_ja) = match raw.get("label") {
        Some(l) if l.as_object().is_some() => {
            let en = l.get_str("en").unwrap_or("").trim().to_string();
            if en.is_empty() {
                errors.push("background.label.en: required non-empty string".to_string());
            }
            (en, l.get_str("ja").map(|s| s.to_string()))
        }
        _ => {
            errors.push("background.label: required object".to_string());
            (String::new(), None)
        }
    };

    let space = if let Some(sp) = raw.get("space").filter(|v| v.as_object().is_some()) {
        let kind = match sp.get_str("kind") {
            Some("perspective_ground") => "perspective_ground".to_string(),
            Some("open_volume") => "open_volume".to_string(),
            _ => {
                errors.push("background.space.kind: must be perspective_ground | open_volume".to_string());
                "perspective_ground".to_string()
            }
        };
        let hy = sp
            .get("horizonY")
            .and_then(|v| check_num(v, "background.space.horizonY", 0.05, 0.85, &mut errors))
            .unwrap_or(0.45);
        let fb = sp
            .get("floorBottomY")
            .and_then(|v| check_num(v, "background.space.floorBottomY", 0.4, 0.99, &mut errors))
            .unwrap_or(0.89);
        let pp = sp
            .get("perspPow")
            .and_then(|v| check_num(v, "background.space.perspPow", 0.4, 3.0, &mut errors))
            .unwrap_or(1.38);
        if fb <= hy + 0.04 {
            errors.push("background.space: floorBottomY must exceed horizonY + 0.04".to_string());
        }
        let scale_range = sp
            .get("scaleRange")
            .and_then(|v| parse_vec2(v, "background.space.scaleRange", 0.1, 2.5, &mut errors))
            .unwrap_or([0.42, 1.2]);
        let water = sp.get("water").and_then(|wv| {
            if wv.as_object().is_none() {
                errors.push("background.space.water: expected object".to_string());
                return None;
            }
            let mode = match wv.get_str("mode") {
                Some("all") => WaterMode::All,
                Some("front") => WaterMode::Front,
                _ => {
                    errors.push("background.space.water.mode: must be all | front".to_string());
                    WaterMode::Front
                }
            };
            let surface_y = wv
                .get("surfaceY")
                .and_then(|v| check_num(v, "background.space.water.surfaceY", 0.05, 0.95, &mut errors))
                .unwrap_or(0.57);
            let shore_z = opt_num(wv, "shoreZ", "background.space.water", 0.1, 0.9, &mut errors).unwrap_or(0.44);
            let shore_wave_amp = opt_num(wv, "shoreWaveAmp", "background.space.water", 0.0, 0.25, &mut errors).unwrap_or(0.04);
            let shore_wave_freq = wv.get_f64("shoreWaveFreq").unwrap_or(1.0);
            let depth_range = wv
                .get("depthRange")
                .and_then(|v| parse_vec2(v, "background.space.water.depthRange", 0.05, 0.98, &mut errors))
                .unwrap_or([0.6, 0.9]);
            Some(WaterZone {
                mode,
                surface_y,
                shore_z,
                shore_wave_amp,
                shore_wave_freq,
                depth_range: [depth_range[0].min(depth_range[1]), depth_range[0].max(depth_range[1])],
            })
        });
        let mut perches = Vec::new();
        if let Some(parr) = sp.get("perches").and_then(|v| v.as_array()) {
            if parr.len() > 16 {
                errors.push("background.space.perches: max 16 perches".to_string());
            }
            for (i, pv) in parr.iter().enumerate() {
                let pid = pv.get_str("id").unwrap_or("").to_string();
                if !is_valid_id(&pid) {
                    errors.push(format!("background.space.perches[{i}].id: invalid id"));
                }
                let px = opt_num(pv, "x", &format!("background.space.perches[{i}]"), 0.04, 0.96, &mut errors).unwrap_or(0.5);
                let pz = opt_num(pv, "z", &format!("background.space.perches[{i}]"), 0.06, 0.94, &mut errors).unwrap_or(0.5);
                let py = opt_num(pv, "y", &format!("background.space.perches[{i}]"), 0.06, 0.94, &mut errors).unwrap_or(0.5);
                let width = opt_num(pv, "width", &format!("background.space.perches[{i}]"), 0.02, 0.5, &mut errors).unwrap_or(0.08);
                let mut kinds = Vec::new();
                if let Some(karr) = pv.get("kinds").and_then(|v| v.as_array()) {
                    for kv in karr {
                        match kv.as_str() {
                            Some("bird") => kinds.push(PerchKind::Bird),
                            Some("jump") => kinds.push(PerchKind::Jump),
                            Some("any") => kinds.push(PerchKind::Any),
                            other => errors.push(format!("background.space.perches[{i}].kinds: invalid {other:?}")),
                        }
                    }
                }
                if kinds.is_empty() {
                    kinds.push(PerchKind::Any);
                }
                perches.push(StagePerch {
                    id: pid,
                    x: px,
                    z: pz,
                    y: py,
                    width,
                    kinds,
                });
            }
        }
        BackgroundSpaceSpec {
            kind,
            horizon_y: hy,
            floor_bottom_y: fb,
            persp_pow: pp,
            scale_min: scale_range[0],
            scale_max: scale_range[1],
            water,
            perches,
        }
    } else {
        errors.push("background.space: required object".to_string());
        BackgroundSpaceSpec {
            kind: "perspective_ground".to_string(),
            horizon_y: 0.45,
            floor_bottom_y: 0.89,
            persp_pow: 1.38,
            scale_min: 0.42,
            scale_max: 1.2,
            water: None,
            perches: Vec::new(),
        }
    };

    let astronomy = if let Some(ast) = raw.get("astronomy") {
        AstronomySpec {
            enabled: ast.get_bool("enabled").unwrap_or(false),
            default_lat: ast.get_f64("defaultLat").unwrap_or(35.6762),
            default_lon: ast.get_f64("defaultLon").unwrap_or(139.6503),
            default_tz_offset_min: ast.get_f64("defaultTzOffsetMin").unwrap_or(540.0),
            location_label: ast.get_str("locationLabel").unwrap_or("Tokyo").to_string(),
        }
    } else {
        AstronomySpec::default()
    };

    let weather = if let Some(w) = raw.get("weather") {
        WeatherSpec {
            enabled: w.get_bool("enabled").unwrap_or(false),
            default_mode: w.get_str("default").unwrap_or("clear").to_string(),
        }
    } else {
        WeatherSpec::default()
    };

    let default_theme = raw.get_str("defaultTheme").map(|s| s.to_string());

    let mut themes = HashMap::new();
    if let Some(t_entries) = raw.get("themes").and_then(|v| v.as_object()) {
        for (tkey, tv) in t_entries {
            let p = format!("background.themes.{tkey}");
            if tv.as_object().is_none() {
                errors.push(format!("{p}: expected object"));
                continue;
            }
            let is_dark = match tv.get_bool("isDark") {
                Some(b) => b,
                None => {
                    errors.push(format!("{p}.isDark: expected boolean"));
                    false
                }
            };
            let bg_str = tv.get_str("background").unwrap_or("").to_string();
            let bg_rgb = match parse_hex_color(&bg_str) {
                Some(rgb) => rgb,
                None => {
                    errors.push(format!("{p}.background: expected #rrggbb"));
                    (0, 0, 0)
                }
            };
            let mono_ink = tv
                .get("monoInk")
                .and_then(|v| parse_rgb(v, &format!("{p}.monoInk"), &mut errors))
                .unwrap_or((30, 30, 30));

            let opt_rgb = |k: &str, errs: &mut Vec<String>| -> Option<Rgb> {
                tv.get(k).and_then(|v| parse_rgb(v, &format!("{p}.{k}"), errs))
            };
            let light_dir = tv
                .get("lightDir")
                .and_then(|v| parse_vec3(v, &format!("{p}.lightDir"), -2.0, 2.0, &mut errors));

            themes.insert(
                tkey.clone(),
                BackgroundThemeColorsSpec {
                    is_dark,
                    background: bg_str,
                    background_rgb: bg_rgb,
                    sky_top: opt_rgb("skyTop", &mut errors),
                    sky_mid: opt_rgb("skyMid", &mut errors),
                    sky_horizon: opt_rgb("skyHorizon", &mut errors),
                    light_dir,
                    rim_color: opt_rgb("rimColor", &mut errors),
                    rim_strength: tv.get_f64("rimStrength"),
                    mono_ink,
                    mono_mid: opt_rgb("monoMid", &mut errors),
                    mono_muted: opt_rgb("monoMuted", &mut errors),
                    mono_accent: opt_rgb("monoAccent", &mut errors),
                    cloud_light: opt_rgb("cloudLight", &mut errors),
                    cloud_shade: opt_rgb("cloudShade", &mut errors),
                    celestial: opt_rgb("celestial", &mut errors),
                    celestial_glow: opt_rgb("celestialGlow", &mut errors),
                    accent_far: opt_rgb("accentFar", &mut errors),
                    accent_near: opt_rgb("accentNear", &mut errors),
                    ground: opt_rgb("ground", &mut errors),
                    mote: opt_rgb("mote", &mut errors),
                    shadow: opt_rgb("shadow", &mut errors),
                    ball: opt_rgb("ball", &mut errors),
                },
            );
        }
        if !themes.contains_key("day") {
            errors.push("background.themes.day: required object".to_string());
        }
    } else {
        errors.push("background.themes.day: required object".to_string());
    }

    let layers = parse_layers(raw.get("layers"), &mut errors);

    if !errors.is_empty() {
        return Err(format!("Invalid BackgroundSpecV1:\n- {}", errors.join("\n- ")));
    }

    Ok(BackgroundSpecV1 {
        id,
        label_en,
        label_ja,
        space,
        astronomy,
        weather,
        default_theme,
        themes,
        layers,
    })
}

fn parse_hill_curve(v: &JsonValue) -> HillCurveSpec {
    HillCurveSpec {
        base: v.get_f64("base").unwrap_or(0.06),
        amp1: v.get_f64("amp1").unwrap_or(0.03),
        freq1: v.get_f64("freq1").unwrap_or(4.5),
        phase1: v.get_f64("phase1").unwrap_or(0.5),
        amp2: v.get_f64("amp2").unwrap_or(0.012),
        freq2: v.get_f64("freq2").unwrap_or(9.0),
        phase2: v.get_f64("phase2").unwrap_or(1.5),
    }
}

fn parse_str_list(v: Option<&JsonValue>) -> Option<Vec<String>> {
    v.and_then(|arr| arr.as_array()).map(|a| {
        a.iter()
            .filter_map(|item| item.as_str().map(|s| s.to_string()))
            .collect()
    })
}

fn first_char(v: Option<&str>, fallback: char) -> char {
    v.and_then(|s| s.chars().next()).unwrap_or(fallback)
}

fn parse_layers(layers_opt: Option<&JsonValue>, errors: &mut Vec<String>) -> Vec<BackgroundLayerSpec> {
    let Some(arr) = layers_opt.and_then(|v| v.as_array()) else {
        errors.push("background.layers: required array".to_string());
        return Vec::new();
    };
    if arr.len() > 32 {
        errors.push("background.layers: max 32 layers".to_string());
    }
    let mut out = Vec::with_capacity(arr.len());
    for (i, lv) in arr.iter().enumerate() {
        let Some(kind) = lv.get_str("type") else {
            errors.push(format!("background.layers[{i}]: expected object with type"));
            continue;
        };
        let layer = match kind {
            "sky_gradient" => BackgroundLayerSpec::SkyGradient {
                use_time_curves: lv.get_bool("useTimeCurves").unwrap_or(false),
                density_top: lv.get_f64("densityTop").unwrap_or(0.45),
                density_bottom: lv.get_f64("densityBottom").unwrap_or(0.12),
            },
            "stars" => BackgroundLayerSpec::Stars {
                count: lv.get_f64("count").map(|n| n as usize).unwrap_or(42),
                shooting_star: lv.get_bool("shootingStar").unwrap_or(true),
                themes: parse_str_list(lv.get("themes")),
            },
            "celestial" => BackgroundLayerSpec::Celestial {
                sun: lv.get_bool("sun").unwrap_or(true),
                moon: lv.get_bool("moon").unwrap_or(true),
                fixed_sun: lv
                    .get("fixedSun")
                    .and_then(|v| parse_vec2(v, "celestial.fixedSun", 0.0, 1.0, errors)),
                fixed_moon: lv
                    .get("fixedMoon")
                    .and_then(|v| parse_vec2(v, "celestial.fixedMoon", 0.0, 1.0, errors)),
            },
            "clouds" => BackgroundLayerSpec::Clouds {
                stretch: lv.get_f64("stretch"),
                threshold_offset: lv.get_f64("thresholdOffset").unwrap_or(0.0),
            },
            "hills" => {
                let far = lv
                    .get("far")
                    .map(parse_hill_curve)
                    .unwrap_or_else(|| parse_hill_curve(&JsonValue::Null));
                let near = lv.get("near").map(parse_hill_curve);
                let crest_arr = lv.get("crestGlyphs").and_then(|v| v.as_array());
                let crest = [
                    crest_arr.and_then(|a| a.first()?.as_str()?.chars().next()).unwrap_or('^'),
                    crest_arr.and_then(|a| a.get(1)?.as_str()?.chars().next()).unwrap_or('~'),
                ];
                let fill_near_arr = lv.get("fillNear").and_then(|v| v.as_array());
                let fill_near = [
                    fill_near_arr.and_then(|a| a.first()?.as_str()?.chars().next()).unwrap_or(':'),
                    fill_near_arr.and_then(|a| a.get(1)?.as_str()?.chars().next()).unwrap_or(';'),
                ];
                BackgroundLayerSpec::Hills {
                    far,
                    near,
                    crest_glyphs: crest,
                    fill_far: first_char(lv.get_str("fillFar"), '.'),
                    fill_near,
                }
            }
            "water_surface" => BackgroundLayerSpec::WaterSurface {
                surface_y: lv.get_f64("surfaceY").unwrap_or(0.14),
                wave_amp: lv.get_f64("waveAmp").unwrap_or(0.7),
                wave_freq: lv.get_f64("waveFreq").unwrap_or(0.28),
                caustic_rays: lv.get_bool("causticRays").unwrap_or(true),
                ray_count: lv.get_f64("rayCount").map(|n| n as usize).unwrap_or(5),
                color_slot: lv.get_str("colorSlot").unwrap_or("skyTop").to_string(),
            },
            "tank_frame" => BackgroundLayerSpec::TankFrame {
                hood_height_y: lv.get_f64("hoodHeightY").unwrap_or(0.14),
                wall_bottom_y: lv.get_f64("wallBottomY"),
                rock_silhouette: lv.get_bool("rockSilhouette").unwrap_or(true),
                caustic_rays: lv.get_bool("causticRays").unwrap_or(true),
                caustic_bed: lv.get_bool("causticBed").unwrap_or(true),
                ray_count: lv.get_f64("rayCount").map(|n| (n as usize).max(1)).unwrap_or(5),
                glass_sheen: lv.get_bool("glassSheen").unwrap_or(true),
            },
            "shoreline" => {
                let f_arr = lv.get("foamGlyphs").and_then(|v| v.as_array());
                let foam_glyphs = [
                    f_arr.and_then(|a| a.first()?.as_str()?.chars().next()).unwrap_or('~'),
                    f_arr.and_then(|a| a.get(1)?.as_str()?.chars().next()).unwrap_or('-'),
                ];
                BackgroundLayerSpec::Shoreline {
                    foam_glyphs,
                    caustic_bed: lv.get_bool("causticBed").unwrap_or(true),
                    bank_slope_rows: lv.get_f64("bankSlopeRows").map(|n| n as usize).unwrap_or(2),
                    ripples: lv.get_bool("ripples").unwrap_or(true),
                }
            }
            "seaweed" => {
                let mut strands = Vec::new();
                if let Some(sarr) = lv.get("strands").and_then(|v| v.as_array()) {
                    for sv in sarr {
                        let g_arr = sv.get("glyphs").and_then(|v| v.as_array());
                        let glyphs = [
                            g_arr.and_then(|a| a.first()?.as_str()?.chars().next()).unwrap_or('('),
                            g_arr.and_then(|a| a.get(1)?.as_str()?.chars().next()).unwrap_or(')'),
                        ];
                        strands.push(SeaweedStrandSpec {
                            x: sv.get_f64("x").unwrap_or(0.5),
                            height: sv.get_f64("height").unwrap_or(0.25),
                            sway_freq: sv.get_f64("swayFreq").unwrap_or(1.8),
                            sway_amp: sv.get_f64("swayAmp").unwrap_or(1.2),
                            phase: sv.get_f64("phase"),
                            glyphs,
                            z: sv.get_f64("z"),
                            foreground: sv.get_bool("foreground").unwrap_or(false),
                            depth: sv.get_f64("depth"),
                        });
                    }
                }
                BackgroundLayerSpec::Seaweed {
                    strands,
                    color_slot: lv.get_str("colorSlot").unwrap_or("accentNear").to_string(),
                }
            }
            "room_frame" => {
                let window = lv.get("window").map(|wv| RoomWindowSpec {
                    x0: wv.get_f64("x0").unwrap_or(0.24),
                    x1: wv.get_f64("x1").unwrap_or(0.76),
                    y0: wv.get_f64("y0").unwrap_or(0.08),
                    y1: wv.get_f64("y1").unwrap_or(0.36),
                    mullions: wv.get_bool("mullions").unwrap_or(true),
                    show_sky: wv.get_bool("showSky").unwrap_or(true),
                });
                BackgroundLayerSpec::RoomFrame {
                    wall_bottom_y: lv.get_f64("wallBottomY"),
                    floor_pattern: lv.get_str("floorPattern").unwrap_or("tatami").to_string(),
                    window,
                }
            }
            "ground_scatter" => {
                let glyphs: Vec<char> = lv
                    .get("glyphs")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|g| g.as_str()?.chars().next()).collect())
                    .filter(|v: &Vec<char>| !v.is_empty())
                    .unwrap_or_else(|| vec!['\'', '"', '.', ',']);
                BackgroundLayerSpec::GroundScatter {
                    density_far: lv.get_f64("densityFar").unwrap_or(0.006),
                    density_near: lv.get_f64("densityNear").unwrap_or(0.055),
                    glyphs,
                    accent_glyph: first_char(lv.get_str("accentGlyph"), '*'),
                    accent_chance: lv.get_f64("accentChance").unwrap_or(0.06),
                    color_slot: lv.get_str("colorSlot").unwrap_or("ground").to_string(),
                }
            }
            "horizon_line" => BackgroundLayerSpec::HorizonLine {
                glyph: first_char(lv.get_str("glyph"), '-'),
                step: lv.get_f64("step").map(|n| (n as usize).max(1)).unwrap_or(2),
                color_slot: lv.get_str("colorSlot").unwrap_or("monoMuted").to_string(),
            },
            "motes" => {
                let glyphs: Vec<char> = lv
                    .get("glyphs")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|g| g.as_str()?.chars().next()).collect())
                    .filter(|v: &Vec<char>| !v.is_empty())
                    .unwrap_or_else(|| vec!['*', '.']);
                let y_range = lv
                    .get("yRange")
                    .and_then(|v| parse_vec2(v, "motes.yRange", 0.0, 1.0, errors))
                    .unwrap_or([0.46, 0.84]);
                BackgroundLayerSpec::Motes {
                    count: lv.get_f64("count").map(|n| n as usize).unwrap_or(9),
                    glyphs,
                    themes: parse_str_list(lv.get("themes")),
                    y_range,
                    drift: lv.get_str("drift").unwrap_or("firefly").to_string(),
                    speed: lv.get_f64("speed").unwrap_or(1.0),
                    color_slot: lv.get_str("colorSlot").unwrap_or("mote").to_string(),
                }
            }
            "precipitation" => BackgroundLayerSpec::Precipitation,
            "ascii_props" => {
                let mut items = Vec::new();
                if let Some(iarr) = lv.get("items").and_then(|v| v.as_array()) {
                    for (k, iv) in iarr.iter().enumerate() {
                        let lines: Vec<String> = iv
                            .get("lines")
                            .and_then(|v| v.as_array())
                            .map(|a| a.iter().filter_map(|s| s.as_str().map(|x| x.to_string())).collect())
                            .unwrap_or_default();
                        if lines.len() > 24 {
                            errors.push(format!("background.layers[{i}].items[{k}].lines: max 24 lines"));
                        }
                        if lines.iter().any(|l| l.chars().count() > 48) {
                            errors.push(format!("background.layers[{i}].items[{k}].lines: line max 48 chars"));
                        }
                        let foreground = iv.get_bool("foreground").unwrap_or(false);
                        let z = iv.get_f64("z");
                        let explicit_depth = iv.get_f64("depth");
                        let depth = if foreground {
                            explicit_depth.unwrap_or(3.2)
                        } else if let Some(zv) = z {
                            crate::core::scene::depth_for_z(zv) + 2.8
                        } else {
                            explicit_depth.unwrap_or(86.0)
                        };
                        items.push(AsciiPropItemSpec {
                            x: iv.get_f64("x").unwrap_or(0.5),
                            y: iv.get_f64("y").unwrap_or(0.5),
                            anchor: iv.get_str("anchor").unwrap_or("bottom").to_string(),
                            lines,
                            color_slot: iv.get_str("colorSlot").unwrap_or("monoMid").to_string(),
                            depth,
                            z,
                            foreground,
                            themes: parse_str_list(iv.get("themes")),
                        });
                    }
                }
                BackgroundLayerSpec::AsciiProps { items }
            }
            other => {
                errors.push(format!("background.layers[{i}].type: unknown layer \"{other}\""));
                continue;
            }
        };
        out.push(layer);
    }
    out
}

#[derive(Clone, Debug)]
pub struct ZooPackV1 {
    pub animals: Vec<AnimalSpecV1>,
    pub backgrounds: Vec<BackgroundSpecV1>,
}

pub fn parse_zoo_pack(raw: &JsonValue) -> Result<ZooPackV1, String> {
    let mut errors = Vec::new();
    scan_safety(raw, "zooPack", 0, &mut errors);
    if raw.as_object().is_none() {
        return Err("zooPack: root must be object".to_string());
    }
    if raw.get_f64("schemaVersion") != Some(1.0) {
        errors.push("zooPack.schemaVersion: must be 1".to_string());
    }
    let mut animals = Vec::new();
    match raw.get("animals").and_then(|v| v.as_array()) {
        Some(arr) => {
            for (i, a) in arr.iter().enumerate() {
                match parse_animal_spec(a) {
                    Ok(spec) => animals.push(spec),
                    Err(e) => errors.push(format!("animals[{i}]: {e}")),
                }
            }
        }
        None => errors.push("zooPack.animals: required array".to_string()),
    }
    let mut backgrounds = Vec::new();
    match raw.get("backgrounds").and_then(|v| v.as_array()) {
        Some(arr) => {
            for (i, b) in arr.iter().enumerate() {
                match parse_background_spec(b) {
                    Ok(spec) => backgrounds.push(spec),
                    Err(e) => errors.push(format!("backgrounds[{i}]: {e}")),
                }
            }
        }
        None => errors.push("zooPack.backgrounds: required array".to_string()),
    }
    if !errors.is_empty() {
        return Err(format!("Invalid ZooPackV1:\n- {}", errors.join("\n- ")));
    }
    Ok(ZooPackV1 { animals, backgrounds })
}
