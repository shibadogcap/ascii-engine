use std::any::Any;
use std::sync::Arc;

use crate::core::character::{
    ActorBounds, ActorRenderContext, ActorUpdateContext, CastItem, CharacterActor,
    PlayMode, SocialDirective, WorldEvent,
};
use crate::core::grid::Grid;
use crate::core::math::{angle_diff, clamp, lerp, mulberry32, v3, V3};
use crate::core::quadruped::{
    create_feet, solve2, solve_canine_hind_leg, update_feet_with_params, Foot, FrontLeg,
    QuadGaitParams,
};
use crate::core::scene::{Particle, PerchKind, SceneSpace, StagePerch, Viewport, WaterMode, WaterZone};
use crate::core::sdf::{render_sdf_actor, SdfRenderOpts};
use crate::data::sdf_runtime::{BipedLegPose, DataAnimalPose, DataAnimalSdfVolume, WingPose};
use crate::data::spec::{AnimalSpecV1, BallReaction, LocomotionKind, QuadGaitMode};

#[derive(Clone, Copy, PartialEq, Eq)]
enum PerchPhase {
    None,
    Approach,
    JumpingUp,
    Perched,
    JumpingDown,
}

#[derive(Clone)]
struct CachedPeer {
    id: usize,
    x: f64,
    z: f64,
    speed: f64,
    active_perch_id: Option<String>,
    play_mode: PlayMode,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BallPhase {
    Idle,
    Alert,
    Chasing,
    Pickup,
    Returning,
    Presenting,
    Stalk,
    Admire,
}

pub struct DataCharacterActor {
    id: usize,
    spec: Arc<AnimalSpecV1>,
    variant: String,
    size: f64,
    collar: bool,
    x: f64,
    z: f64,
    world_x: f64,
    world_z: f64,
    heading: f64,
    speed: f64,
    turn_rate: f64,
    spine_bend: f64,
    behavior: String,
    ball_phase: BallPhase,
    ball_timer: f64,
    dip_blend: f64,
    day_phase: String,
    is_visitor: bool,
    play_mode: PlayMode,
    play_partner_id: Option<usize>,
    play_sign: f64,
    play_anchor_x: f64,
    play_anchor_z: f64,
    exit_x: f64,
    visitor_entered: bool,
    target_x: f64,
    target_z: f64,
    cruise_speed: f64,
    jump_offset: f64,
    jump_vel: f64,
    time: f64,
    behavior_timer: f64,
    blink_timer: f64,
    blink_duration: f64,
    ear_twitch_timer: f64,
    pet_timer: f64,
    particle_timer: f64,
    gait_phase: f64,
    feet: Option<[Foot; 4]>,
    gait_params: Option<QuadGaitParams>,
    paw_y: f64,
    hop_cycle: f64,
    hop_active: bool,
    hop_is_bound_style: bool,
    body_pitch: f64,
    bank_roll: f64,
    swim_y_norm: f64,
    target_swim_y: f64,
    swim_vy: f64,
    air_lift_norm: f64,
    target_air_lift: f64,
    air_vy: f64,
    wing_fold_blend: f64,
    glide_blend: f64,
    swim_blend: f64,
    active_perch_id: Option<String>,
    perch_phase: PerchPhase,
    perch_lift_norm: f64,
    support_lift_norm: f64,
    perch_jump_t: f64,
    perch_start_x: f64,
    perch_start_z: f64,
    perch_start_lift: f64,
    perch_target_x: f64,
    perch_target_z: f64,
    perch_target_lift: f64,
    pending_rest_behavior: Option<String>,
    prev_in_water: bool,
    water_depth_init: bool,
    pace_mult: f64,
    pace_timer: f64,
    cached_water: Option<WaterZone>,
    cached_perches: Vec<StagePerch>,
    cached_space_y: (f64, f64, f64),
    cached_peers: Vec<CachedPeer>,
    sit_blend: f64,
    nap_blend: f64,
    sniff_blend: f64,
    stretch_blend: f64,
    stalk_blend: f64,
    run_blend: f64,
    look_pitch: f64,
    look_yaw: f64,
    smooth_tongue: f64,
    wag_boost: f64,
    undulate_phase_acc: f64,
    tail_wag_phase: f64,
    tail_sway_phase: f64,
    last_scale_px: f64,
    last_css_h: f64,
    rng_seed: u32,
}

impl DataCharacterActor {
    pub fn new(spec: Arc<AnimalSpecV1>, id: usize, item: &CastItem) -> Self {
        let mut rng_state = ((id as u32).wrapping_add(1)).wrapping_mul(0x9e37_79b9);
        let mut rng = mulberry32(rng_state);
        rng_state = rng_state.wrapping_add(1);

        let raw_var = item.variant.as_deref().unwrap_or(&spec.default_variant);
        let variant = if spec.variants.contains_key(raw_var) {
            raw_var.to_string()
        } else {
            spec.default_variant.clone()
        };
        let size = if item.size > 0.0 { item.size } else { spec.default_size };
        let collar = item
            .collar
            .unwrap_or_else(|| spec.collar.as_ref().is_some_and(|c| c.enabled_by_default));

        let behavior = normalize_behavior(&spec, item.behavior.as_deref());
        let is_bound_spec = spec.locomotion == LocomotionKind::Quadruped
            && spec
                .rig
                .quadruped
                .as_ref()
                .is_some_and(|q| q.gait.mode == QuadGaitMode::Bound);
        let is_sprint_init =
            behavior == "zoomies" || (is_bound_spec && (behavior == "hop" || behavior == "trot"));
        let go_right_init = if (0.35..=0.65).contains(&item.x) {
            item.heading.cos() >= 0.0
        } else {
            item.x < 0.5
        };
        let target_x = if is_sprint_init {
            if go_right_init { 0.84 } else { 0.16 }
        } else {
            clamp(item.x + item.heading.cos() * 0.28, 0.16, 0.84)
        };
        let target_z = clamp(item.z + item.heading.sin() * 0.24, 0.18, 0.84);
        let init_time = rng() * 10.0;
        let (c_min, c_max) = (spec.behavior.cruise_min, spec.behavior.cruise_max);
        let cruise_speed = c_min + rng() * (c_max - c_min).max(0.05);

        let paw_y = spec.rig.paw_y;
        let (feet, gait_params) = if spec.locomotion == LocomotionKind::Quadruped {
            if let Some(q) = &spec.rig.quadruped {
                let gp = QuadGaitParams {
                    trot_threshold: q.gait.trot_threshold,
                    trot_blend_width: q.gait.trot_blend_width,
                    walk_swing_duty: q.gait.walk_swing_duty,
                    trot_swing_duty: q.gait.trot_swing_duty,
                    min_foot_travel: q.gait.min_foot_travel,
                    max_foot_travel: q.gait.max_foot_travel,
                    foot_travel_speed_gain: q.gait.foot_travel_speed_gain,
                    max_reach_ahead: q.gait.max_reach_ahead,
                    front_reach_bonus: q.gait.front_reach_bonus,
                    min_lift: q.gait.min_lift,
                    max_lift: q.gait.max_lift,
                    lift_max_speed: q.gait.lift_max_speed,
                    tether_radius: q.gait.tether_radius,
                };
                (Some(create_feet(q.sockets, item.heading, paw_y)), Some(gp))
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };

        let (swim_y_norm, target_swim_y) = if spec.locomotion == LocomotionKind::Swim {
            let (dy0, dy1) = spec
                .rig
                .swim
                .as_ref()
                .map(|s| (s.depth_min, s.depth_max))
                .unwrap_or((0.22, 0.82));
            let y0 = clamp(dy0 + rng() * (dy1 - dy0).max(0.05), dy0, dy1);
            let y1 = clamp(dy0 + rng() * (dy1 - dy0).max(0.05), dy0, dy1);
            (y0, y1)
        } else if spec.rig.aquatic.is_some() {
            (0.28 + rng() * 0.44, 0.28 + rng() * 0.44)
        } else {
            (0.48, 0.48)
        };
        let (air_lift_norm, target_air_lift, wing_fold_blend) =
            if spec.locomotion == LocomotionKind::Hover {
                let can_perch = spec.rig.hover.as_ref().is_none_or(|h| h.can_perch);
                let (hy0, hy1) = spec
                    .rig
                    .hover
                    .as_ref()
                    .map(|h| (h.flight_min, h.flight_max))
                    .unwrap_or((0.16, 0.44));
                let starts_flying =
                    !can_perch || matches!(behavior.as_str(), "trot" | "zoomies" | "hop");
                if starts_flying {
                    let h = hy0 + rng() * (hy1 - hy0).max(0.04);
                    (h, h, 0.0)
                } else {
                    (0.0, 0.0, 1.0)
                }
            } else {
                (0.0, 0.0, 0.0)
            };

        let mut actor = Self {
            id,
            spec,
            variant,
            size,
            collar,
            x: item.x,
            z: item.z,
            world_x: 0.0,
            world_z: 0.0,
            heading: item.heading,
            speed: 0.0,
            turn_rate: 0.0,
            spine_bend: 0.0,
            behavior,
            ball_phase: BallPhase::Idle,
            ball_timer: 0.0,
            dip_blend: 0.0,
            day_phase: "day".to_string(),
            is_visitor: false,
            play_mode: PlayMode::None,
            play_partner_id: None,
            play_sign: 1.0,
            play_anchor_x: 0.5,
            play_anchor_z: 0.56,
            exit_x: 1.18,
            visitor_entered: false,
            target_x,
            target_z,
            cruise_speed,
            jump_offset: 0.0,
            jump_vel: 0.0,
            time: init_time,
            behavior_timer: 5.5 + rng() * 5.5,
            blink_timer: 2.4 + rng() * 4.0,
            blink_duration: 0.0,
            ear_twitch_timer: 3.5 + rng() * 5.5,
            pet_timer: 0.0,
            particle_timer: 0.0,
            gait_phase: 0.0,
            feet,
            gait_params,
            paw_y,
            hop_cycle: 0.0,
            hop_active: false,
            hop_is_bound_style: false,
            body_pitch: 0.0,
            bank_roll: 0.0,
            swim_y_norm,
            target_swim_y,
            swim_vy: 0.0,
            air_lift_norm,
            target_air_lift,
            air_vy: 0.0,
            wing_fold_blend,
            glide_blend: 0.0,
            swim_blend: 0.0,
            active_perch_id: None,
            perch_phase: PerchPhase::None,
            perch_lift_norm: 0.0,
            support_lift_norm: 0.0,
            perch_jump_t: 0.0,
            perch_start_x: item.x,
            perch_start_z: item.z,
            perch_start_lift: 0.0,
            perch_target_x: item.x,
            perch_target_z: item.z,
            perch_target_lift: 0.0,
            pending_rest_behavior: None,
            prev_in_water: false,
            water_depth_init: false,
            pace_mult: 1.0,
            pace_timer: 1.6 + rng() * 2.4,
            last_css_h: 0.0,
            cached_water: None,
            cached_perches: Vec::new(),
            cached_space_y: (0.45, 0.89, 1.38),
            cached_peers: Vec::new(),
            sit_blend: 0.0,
            nap_blend: 0.0,
            sniff_blend: 0.0,
            stretch_blend: 0.0,
            stalk_blend: 0.0,
            run_blend: 0.0,
            look_pitch: 0.0,
            look_yaw: 0.0,
            smooth_tongue: 0.0,
            wag_boost: 0.0,
            undulate_phase_acc: init_time * 2.2,
            tail_wag_phase: init_time * 3.0,
            tail_sway_phase: init_time * 2.0,
            last_scale_px: 0.0,
            rng_seed: rng_state.max(1),
        };
        actor.pace_mult = actor.sample_pace_mult();
        actor.snap_still();
        actor
    }

    fn size_scale(&self) -> f64 {
        self.spec
            .variants
            .get(&self.variant)
            .map(|v| v.size_scale)
            .unwrap_or(1.0)
    }

    fn effective_size(&self) -> f64 {
        self.size * self.size_scale()
    }

    fn sample_pace_mult(&mut self) -> f64 {
        let pv = self.spec.behavior.pace_variation;
        let burst = self.spec.behavior.burst_chance;
        if pv <= 0.0 && burst <= 0.0 {
            return 1.0;
        }
        if self.next_rand() < burst {
            return 1.24 + self.next_rand() * 0.28;
        }
        let r = self.next_rand() * 2.0 - 1.0;
        clamp(1.0 + r * pv, 0.72, 1.48)
    }

    fn has_aquatic_mode(&self) -> bool {
        self.spec.rig.aquatic.is_some()
    }

    fn cached_z_to_y_norm(&self, z: f64) -> f64 {
        let (h, fb, pp) = self.cached_space_y;
        h + z.clamp(0.0, 1.0).powf(pp) * (fb - h)
    }

    fn cached_shore_z(&self, norm_x: f64) -> f64 {
        let Some(wz) = &self.cached_water else {
            return 1.2;
        };
        if wz.mode == WaterMode::All {
            return 0.0;
        }
        let freq = wz.shore_wave_freq.max(0.1);
        let w1 = (norm_x * std::f64::consts::PI * 1.45 * freq + 0.4 + self.time * 0.45).sin()
            * wz.shore_wave_amp;
        let w2 = (norm_x * std::f64::consts::PI * 3.1 * freq - 0.6).cos() * wz.shore_wave_amp * 0.35;
        clamp(wz.shore_z + w1 + w2, 0.12, 0.88)
    }

    fn cached_in_water(&self, x: f64, z: f64) -> bool {
        match &self.cached_water {
            None => false,
            Some(wz) if wz.mode == WaterMode::All => true,
            Some(_) => z >= self.cached_shore_z(x),
        }
    }

    fn resolve_terrain_z_bounds(&self, space: Option<&dyn SceneSpace>) -> (f64, f64) {
        let wz = space.and_then(|s| s.water_zone()).or(self.cached_water.as_ref());
        let Some(wz) = wz else {
            return (0.06, 0.94);
        };
        if wz.mode == WaterMode::All {
            return (0.06, 0.94);
        }
        let shore_z = space
            .map(|s| s.shore_z_at(self.x, self.time))
            .unwrap_or_else(|| self.cached_shore_z(self.x));
        if self.spec.locomotion == LocomotionKind::Swim {
            let z_min = (shore_z + 0.08)
                .max(wz.shore_z + wz.shore_wave_amp * 1.4 + 0.06)
                .min(0.84);
            return (z_min, 0.94);
        }
        if self.has_aquatic_mode() {
            return (0.1, 0.92);
        }
        if self.spec.locomotion == LocomotionKind::Hover {
            let wants_flight = self.spec.rig.hover.as_ref().is_some_and(|h| !h.can_perch)
                || matches!(self.behavior.as_str(), "trot" | "zoomies" | "hop");
            if wants_flight || self.air_lift_norm > 0.05 {
                return (0.08, 0.88);
            }
            return (0.08, (shore_z - 0.07).max(0.14));
        }
        (0.08, (shore_z - 0.06).max(0.14))
    }

    fn snap_feet_under_body(&mut self) {
        if let Some(feet) = &mut self.feet {
            let ch = self.heading.cos();
            let sh = self.heading.sin();
            for f in feet.iter_mut() {
                f.wx = self.world_x + f.sock_x * ch - f.sock_z * sh;
                f.wz = self.world_z + f.sock_x * sh + f.sock_z * ch;
                f.wy = self.paw_y;
                f.start_x = f.wx;
                f.start_z = f.wz;
                f.target_x = f.wx;
                f.target_z = f.wz;
                f.step = 1.0;
            }
        }
    }

    fn find_available_perch(
        &mut self,
        kind: PerchKind,
        max_lift: f64,
    ) -> Option<StagePerch> {
        if self.cached_perches.is_empty() {
            return None;
        }
        let mut cands: Vec<StagePerch> = Vec::new();
        for p in &self.cached_perches {
            if !p.kinds.iter().any(|&k| k == kind || k == PerchKind::Any) {
                continue;
            }
            let elev = self.cached_z_to_y_norm(p.z) - p.y;
            if kind == PerchKind::Jump && (elev < 0.005 || elev > max_lift) {
                continue;
            }
            if kind == PerchKind::Bird && elev < -0.02 {
                continue;
            }
            let mut occupied = false;
            for peer in &self.cached_peers {
                if peer.id == self.id || peer.play_mode == PlayMode::Leave {
                    continue;
                }
                let dist = ((peer.x - p.x).powi(2) + (peer.z - p.z).powi(2)).sqrt();
                if peer.active_perch_id.as_deref() == Some(p.id.as_str()) || dist < 0.09 {
                    occupied = true;
                    break;
                }
            }
            if !occupied {
                cands.push(p.clone());
            }
        }
        if cands.is_empty() {
            return None;
        }
        cands.sort_by(|a, b| {
            let da = (a.x - self.x).hypot(a.z - self.z);
            let db = (b.x - self.x).hypot(b.z - self.z);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        });
        let pool = if cands.len() > 1 && self.next_rand() < 0.72 {
            2.min(cands.len())
        } else {
            cands.len()
        };
        let idx = ((self.next_rand() * pool as f64).floor() as usize).min(pool - 1);
        Some(cands[idx].clone())
    }

    fn resolve_suspension_params(
        &self,
        is_bound_style: bool,
    ) -> (f64, f64, f64, f64, f64, f64, f64, f64, f64, f64) {
        let g = self.spec.rig.quadruped.as_ref().map(|q| &q.gait);
        let cycle_sec = g
            .and_then(|x| x.bound_cycle_sec)
            .unwrap_or(if is_bound_style { 0.56 } else { 0.44 });
        let height = g
            .and_then(|x| x.bound_height)
            .unwrap_or(if is_bound_style { 0.62 } else { 0.26 });
        let pitch_amp = g
            .and_then(|x| x.bound_pitch_amp)
            .unwrap_or(if is_bound_style { 0.34 } else { 0.2 });
        let crouch = g
            .and_then(|x| x.bound_crouch)
            .unwrap_or(if is_bound_style { 0.052 } else { 0.026 });
        let lead_lag = clamp(
            g.and_then(|x| x.bound_lead_lag)
                .unwrap_or(if is_bound_style { 0.03 } else { 0.14 }),
            0.0,
            0.35,
        );
        let flight_duty = clamp(
            g.and_then(|x| x.bound_flight_duty)
                .unwrap_or(if is_bound_style { 0.62 } else { 0.54 }),
            0.25,
            0.85,
        );
        let stride = g
            .and_then(|x| x.bound_stride)
            .unwrap_or(if is_bound_style { 1.18 } else { 1.06 });
        let spine_flex = g
            .and_then(|x| x.bound_spine_flex)
            .unwrap_or(if is_bound_style { 0.14 } else { 0.07 });
        let crouch_end = (1.0 - flight_duty) * 0.56;
        let flight_end = crouch_end + flight_duty;
        (
            cycle_sec,
            height,
            pitch_amp,
            crouch,
            lead_lag,
            flight_duty,
            crouch_end,
            flight_end,
            stride,
            spine_flex,
        )
    }

    fn is_bound_mode(&self) -> bool {
        if self.spec.locomotion != LocomotionKind::Quadruped {
            return false;
        }
        let mode = self
            .spec
            .rig
            .quadruped
            .as_ref()
            .map(|q| q.gait.mode)
            .unwrap_or(QuadGaitMode::Walk);
        mode == QuadGaitMode::Bound
    }

    fn should_use_suspension(&self, desired_speed: f64, heading_err: f64) -> (bool, bool) {
        if self.spec.locomotion != LocomotionKind::Quadruped {
            return (false, false);
        }
        let moving = desired_speed > 0.05
            || self.ball_phase == BallPhase::Chasing
            || self.play_mode == PlayMode::Chase
            || self.play_mode == PlayMode::Flee;
        if !moving {
            return (false, false);
        }
        let (mode, thr) = self
            .spec
            .rig
            .quadruped
            .as_ref()
            .map(|q| (q.gait.mode, q.gait.gallop_threshold))
            .unwrap_or((QuadGaitMode::Walk, None));
        if mode == QuadGaitMode::Bound {
            return (true, true);
        }
        let max_err = if self.hop_active || self.behavior == "zoomies" {
            2.15
        } else {
            1.75
        };
        if heading_err >= max_err {
            return (false, false);
        }
        if mode == QuadGaitMode::Gallop {
            return (true, false);
        }
        if let Some(t) = thr {
            if desired_speed >= t || (self.hop_active && desired_speed.max(self.speed) >= t * 0.85) {
                return (true, false);
            }
        }
        (false, false)
    }

    fn resolve_swim_depth_range(
        &self,
        space: Option<&dyn SceneSpace>,
        scale_px: Option<f64>,
        css_h: Option<f64>,
    ) -> (f64, f64) {
        let (a0, a1) = self
            .spec
            .rig
            .swim
            .as_ref()
            .map(|s| (s.depth_min, s.depth_max))
            .unwrap_or((0.22, 0.82));
        let wz_opt = space.and_then(|s| s.water_zone()).or(self.cached_water.as_ref());
        if let Some(wz) = wz_opt {
            let (w0, w1) = (wz.depth_range[0], wz.depth_range[1]);
            let scale_use = scale_px.unwrap_or(self.last_scale_px);
            let css_h_use = css_h.unwrap_or(self.last_css_h);
            let top_body_bl = self.spec.bounds.mid_y + 0.46;
            let bob_clear = self
                .spec
                .rig
                .swim
                .as_ref()
                .map(|s| s.bob_amp)
                .unwrap_or(0.06)
                * 0.28;
            let top_clear_norm = if scale_use > 0.0 && css_h_use > 0.0 {
                clamp(((top_body_bl + bob_clear) * scale_use) / css_h_use, 0.12, 0.46)
            } else {
                0.24
            };
            if wz.mode == WaterMode::Front {
                let local_shore_z = space
                    .map(|s| s.shore_z_at(self.x, self.time))
                    .unwrap_or_else(|| self.cached_shore_z(self.x));
                let worst_shore_z = local_shore_z.max(wz.shore_z + wz.shore_wave_amp * 1.4);
                let surf_y = space
                    .map(|s| s.z_to_screen_y(worst_shore_z, 1.0).max(wz.surface_y))
                    .unwrap_or(wz.surface_y);
                let safe_lo = clamp(surf_y + top_clear_norm + 0.025, 0.3, 0.98);
                let safe_hi = clamp(w1.max(safe_lo + 0.03), safe_lo + 0.02, 0.99);
                return (safe_lo, safe_hi);
            }
            let lo = a0.max(w0);
            let hi = a1.min(w1);
            let (base_lo, base_hi) = if hi - lo >= 0.1 { (lo, hi) } else { (w0, w1) };
            let surf_y = wz.surface_y;
            let safe_lo = clamp(base_lo.max(surf_y + top_clear_norm * 0.85), 0.24, 0.78);
            let safe_hi = clamp(base_hi.max(safe_lo + 0.14), safe_lo + 0.1, 0.94);
            return (safe_lo, safe_hi);
        }
        (a0, a1)
    }

    fn compute_base_screen_y(&self, scale_px: f64, css_h: f64, space: &dyn SceneSpace) -> f64 {
        if self.spec.locomotion == LocomotionKind::Swim {
            let (bf, ba) = self
                .spec
                .rig
                .swim
                .as_ref()
                .map(|s| (s.bob_freq, s.bob_amp))
                .unwrap_or((1.6, 0.06));
            let (dy0, dy1) = self.resolve_swim_depth_range(Some(space), Some(scale_px), Some(css_h));
            let y_norm = clamp(self.swim_y_norm, dy0, dy1);
            let bob = (self.time * bf).sin() * ba * scale_px * 0.25;
            let raw_y = y_norm * css_h + bob;
            return if space.water_zone().is_some_and(|w| w.mode == WaterMode::Front) {
                raw_y.max(dy0 * css_h)
            } else {
                raw_y
            };
        }
        let ground_y = space.z_to_screen_y(self.z, css_h) - self.support_lift_norm * css_h;
        if self.has_aquatic_mode() && self.swim_blend > 0.01 {
            if space.water_zone().is_some_and(|w| w.mode == WaterMode::All) {
                let swim_y = self.swim_y_norm * css_h + (self.time * 1.8).sin() * scale_px * 0.04;
                return lerp(ground_y, swim_y, self.swim_blend);
            }
            return ground_y + (self.time * 2.5).sin() * scale_px * 0.032 * self.swim_blend;
        }
        ground_y
    }

    fn compute_screen_lift_px(&self, ground_y: f64, css_h: f64) -> f64 {
        if self.spec.locomotion == LocomotionKind::Hover {
            return (self.air_lift_norm * css_h).min((ground_y - css_h * 0.14).max(0.0));
        }
        (self.perch_lift_norm * css_h).min((ground_y - css_h * 0.12).max(0.0))
    }

    fn next_rand(&mut self) -> f64 {
        let mut r = mulberry32(self.rng_seed);
        self.rng_seed = self.rng_seed.wrapping_add(0x6d2b_79f5).max(1);
        r()
    }

    fn pick_wander_target(&mut self) {
        let wz_opt = self.cached_water.clone();
        let (z_min, z_max) = self.resolve_terrain_z_bounds(None);
        if self.spec.locomotion == LocomotionKind::Swim {
            let (dy0, dy1) = self.resolve_swim_depth_range(None, None, None);
            for attempt in 0..6 {
                let cand = dy0 + self.next_rand() * (dy1 - dy0).max(0.05);
                if (cand - self.swim_y_norm).abs() >= 0.16 || attempt == 5 {
                    self.target_swim_y = cand;
                    break;
                }
            }
        } else if self.has_aquatic_mode() && wz_opt.as_ref().is_some_and(|w| w.mode == WaterMode::All) {
            let wz = wz_opt.as_ref().unwrap();
            let (dy0, dy1) = (wz.depth_range[0], wz.depth_range[1]);
            for attempt in 0..6 {
                let cand = dy0 + self.next_rand() * (dy1 - dy0).max(0.05);
                if (cand - self.swim_y_norm).abs() >= 0.15 || attempt == 5 {
                    self.target_swim_y = cand;
                    break;
                }
            }
        } else if self.spec.locomotion == LocomotionKind::Hover {
            let (hy0, hy1) = self
                .spec
                .rig
                .hover
                .as_ref()
                .map(|h| (h.flight_min, h.flight_max))
                .unwrap_or((0.16, 0.44));
            for attempt in 0..6 {
                let cand = hy0 + self.next_rand() * (hy1 - hy0).max(0.04);
                if (cand - self.air_lift_norm).abs() >= 0.1 || attempt == 5 {
                    self.target_air_lift = cand;
                    break;
                }
            }
        }

        let too_close_resting = |cx: f64, cz: f64, peers: &[CachedPeer], self_id: usize| -> bool {
            for peer in peers {
                if peer.id == self_id || peer.play_mode == PlayMode::Leave {
                    continue;
                }
                if peer.speed < 0.05 && ((cx - peer.x).powi(2) + (cz - peer.z).powi(2)).sqrt() < 0.13 {
                    return true;
                }
            }
            false
        };

        if self.has_aquatic_mode() && wz_opt.as_ref().is_some_and(|w| w.mode == WaterMode::Front) {
            let prefer = self.spec.rig.aquatic.as_ref().map(|a| a.prefer_water).unwrap_or(0.5);
            let want_water = self.next_rand() < prefer;
            for attempt in 0..8 {
                let tx = 0.14 + self.next_rand() * 0.72;
                let shore_z = self.cached_shore_z(tx);
                let tz = if want_water {
                    clamp(
                        shore_z + 0.08 + self.next_rand() * (0.88 - shore_z - 0.08).max(0.06),
                        shore_z + 0.07,
                        0.9,
                    )
                } else {
                    clamp(
                        0.12 + self.next_rand() * (shore_z - 0.19).max(0.05),
                        0.1,
                        (shore_z - 0.06).max(0.14),
                    )
                };
                if !too_close_resting(tx, tz, &self.cached_peers, self.id) || attempt == 7 {
                    self.target_x = tx;
                    self.target_z = tz;
                    return;
                }
            }
        }

        let z_low = z_min.max(0.1);
        let z_high = z_max.min(0.9);
        let z_span = (z_high - z_low).max(0.05);

        if self.behavior == "zoomies"
            || (self.is_bound_mode() && (self.behavior == "hop" || self.behavior == "trot"))
        {
            let go_right = if (0.35..=0.65).contains(&self.x) {
                self.heading.cos() >= 0.0
            } else {
                self.x <= 0.65
            };
            for attempt in 0..4 {
                let tx = if (0.35..=0.65).contains(&self.x) {
                    if go_right {
                        0.72 + self.next_rand() * 0.14
                    } else {
                        0.14 + self.next_rand() * 0.14
                    }
                } else if go_right {
                    0.7 + self.next_rand() * 0.16
                } else {
                    0.14 + self.next_rand() * 0.16
                };
                let tz = clamp(z_low + z_span * (0.28 + self.next_rand() * 0.44), z_low, z_high);
                if !too_close_resting(tx, tz, &self.cached_peers, self.id) || attempt == 3 {
                    self.target_x = tx;
                    self.target_z = tz;
                    return;
                }
            }
        }

        if self.next_rand() < 0.48 {
            for attempt in 0..5 {
                let z_band = if self.z > z_low + z_span * 0.5 {
                    z_low + self.next_rand() * z_span * 0.42
                } else {
                    z_low + z_span * (0.58 + self.next_rand() * 0.42)
                };
                let tx = 0.14 + self.next_rand() * 0.72;
                let tz = clamp(z_band, z_low, z_high);
                if !too_close_resting(tx, tz, &self.cached_peers, self.id) || attempt == 4 {
                    self.target_x = tx;
                    self.target_z = tz;
                    return;
                }
            }
        }

        let base_h = self.heading;
        for _ in 0..8 {
            let spread = (self.next_rand() - 0.5) * std::f64::consts::PI * 1.25;
            let dist = 0.24 + self.next_rand() * 0.36;
            let tx = self.x + (base_h + spread).cos() * dist;
            let tz = self.z + (base_h + spread).sin() * dist;
            if (0.12..=0.88).contains(&tx)
                && (z_low..=z_high).contains(&tz)
                && !too_close_resting(tx, tz, &self.cached_peers, self.id)
            {
                self.target_x = tx;
                self.target_z = tz;
                return;
            }
        }
        self.target_x = 0.16 + self.next_rand() * 0.68;
        self.target_z = z_low + self.next_rand() * z_span;
    }

    pub(crate) fn set_behavior_timed(&mut self, behavior: &str, dur: f64) {
        let prev_was_flight = self.spec.locomotion == LocomotionKind::Hover
            && matches!(self.behavior.as_str(), "trot" | "zoomies" | "hop");
        let next = normalize_behavior(&self.spec, Some(behavior));
        let is_rest = matches!(next.as_str(), "sit" | "nap" | "sniff");
        self.ball_phase = BallPhase::Idle;

        if self.perch_phase == PerchPhase::Approach && !is_rest {
            self.perch_phase = PerchPhase::None;
            self.active_perch_id = None;
            self.pending_rest_behavior = None;
        }
        if self.perch_phase == PerchPhase::Perched && is_rest {
            self.behavior = next;
            self.behavior_timer = dur;
            return;
        }

        if self.spec.behavior.can_perch
            && !matches!(self.spec.locomotion, LocomotionKind::Hover | LocomotionKind::Swim)
            && is_rest
            && self.perch_phase == PerchPhase::None
            && self.play_mode == PlayMode::None
            && !self.cached_in_water(self.x, self.z)
            && self.next_rand() < self.spec.behavior.perch_chance
        {
            let max_lift = self.spec.behavior.max_perch_lift;
            if let Some(perch) = self.find_available_perch(PerchKind::Jump, max_lift) {
                self.active_perch_id = Some(perch.id);
                self.perch_phase = PerchPhase::Approach;
                self.perch_target_x = perch.x;
                self.perch_target_z = perch.z;
                self.perch_target_lift = (self.cached_z_to_y_norm(perch.z) - perch.y).max(0.0);
                self.pending_rest_behavior = Some(next);
                self.behavior = "trot".to_string();
                self.behavior_timer = dur;
                return;
            }
        }

        self.behavior = next.clone();
        self.behavior_timer = dur;

        if self.spec.locomotion == LocomotionKind::Hover {
            if is_rest && self.active_perch_id.is_none() && self.next_rand() < self.spec.behavior.perch_chance.max(0.72) {
                if let Some(perch) = self.find_available_perch(PerchKind::Bird, 1.0) {
                    self.active_perch_id = Some(perch.id);
                    self.target_x = perch.x;
                    self.target_z = perch.z;
                    self.perch_target_x = perch.x;
                    self.perch_target_z = perch.z;
                    self.perch_target_lift = (self.cached_z_to_y_norm(perch.z) - perch.y).max(0.0);
                }
            } else if !is_rest {
                if self.support_lift_norm > 0.0 {
                    self.air_lift_norm += self.support_lift_norm;
                    self.support_lift_norm = 0.0;
                }
                self.active_perch_id = None;
                self.perch_target_lift = 0.0;
            }
        }

        if next == "trot" || next == "zoomies" || (next == "hop" && self.is_bound_mode()) {
            self.pick_wander_target();
            if next == "trot" || next == "hop" {
                let (c_min, c_max) = (self.spec.behavior.cruise_min, self.spec.behavior.cruise_max);
                self.cruise_speed = c_min + self.next_rand() * (c_max - c_min).max(0.05);
                self.pace_mult = self.sample_pace_mult();
                self.pace_timer = 1.6 + self.next_rand() * 2.4;
            }
            if self.spec.locomotion == LocomotionKind::Hover && !prev_was_flight && self.air_lift_norm < 0.06 {
                self.speed = self.speed.max(self.cruise_speed * 0.68);
            }
        } else if next == "hop" {
            self.pick_wander_target();
            self.jump_vel = 1.18;
            self.wag_boost = 0.85;
        }
    }

    fn pick_next_behavior(&mut self) {
        let front_in_water = self.has_aquatic_mode()
            && self.cached_water.as_ref().is_some_and(|w| w.mode == WaterMode::Front)
            && self.cached_in_water(self.x, self.z);
        let apply_beh = |actor: &mut Self, beh: &str, d: f64| {
            if front_in_water && matches!(beh, "sit" | "nap" | "sniff") {
                let dur = 3.5 + actor.next_rand() * 2.5;
                actor.set_behavior_timed("trot", dur);
                let sz = actor.cached_shore_z(actor.x);
                actor.target_x = 0.18 + actor.next_rand() * 0.64;
                actor.target_z = clamp(0.16 + actor.next_rand() * (sz - 0.24).max(0.05), 0.12, (sz - 0.08).max(0.16));
                return;
            }
            actor.set_behavior_timed(beh, d);
        };

        let weights_opt = self
            .spec
            .behavior
            .day_weights
            .get(&self.day_phase)
            .or_else(|| self.spec.behavior.day_weights.get("day"))
            .cloned();
        if let Some(entries) = weights_opt {
            let total: f64 = entries.iter().filter(|(_, w)| *w > 0.0).map(|(_, w)| *w).sum();
            if total > 0.0 {
                let mut pick = self.next_rand() * total;
                for (beh, w) in entries {
                    if w <= 0.0 {
                        continue;
                    }
                    pick -= w;
                    if pick <= 0.0 {
                        let d = if beh == "nap" {
                            9.0 + self.next_rand() * 7.0
                        } else {
                            4.5 + self.next_rand() * 5.0
                        };
                        apply_beh(self, &beh, d);
                        return;
                    }
                }
            }
        }
        let r = self.next_rand();
        if self.day_phase == "night" {
            let beh = if r < 0.72 { "nap" } else if r < 0.88 { "sit" } else { "trot" };
            let d = 8.0 + self.next_rand() * 6.0;
            apply_beh(self, beh, d);
        } else if r < 0.5 {
            let d = 5.5 + self.next_rand() * 5.5;
            apply_beh(self, "trot", d);
        } else if r < 0.72 {
            let d = 4.0 + self.next_rand() * 4.0;
            apply_beh(self, "sit", d);
        } else if r < 0.86 {
            let d = 3.0 + self.next_rand() * 2.5;
            apply_beh(self, "sniff", d);
        } else {
            let d = 3.0 + self.next_rand() * 1.2;
            apply_beh(self, "stretch", d);
        }
    }

    fn emit_spark(
        &mut self,
        particles: &mut Vec<Particle>,
        viewport: &Viewport,
        space: &dyn SceneSpace,
        ch: char,
    ) {
        let scale_px = space.actor_scale_px(viewport.css_w, viewport.css_h, self.z, self.effective_size());
        let base_y = self.compute_base_screen_y(scale_px, viewport.css_h, space);
        let lift_px = self.compute_screen_lift_px(base_y, viewport.css_h);
        let screen_x = self.x * viewport.css_w + self.heading.cos() * scale_px * 0.24;
        let screen_y = base_y - lift_px - scale_px * 0.88;
        particles.push(Particle {
            col_x: (screen_x - viewport.offset_x) / viewport.cell_w.max(1.0),
            row_y: (screen_y - viewport.offset_y) / viewport.cell_h.max(1.0),
            ch,
            age: 0.0,
            max_age: 1.1,
            is_accent: true,
        });
    }

    pub fn compute_pose(&self) -> DataAnimalPose {
        let sp = &self.spec.rig.spine;
        let breath_freq = if self.nap_blend > 0.5 {
            sp.nap_breath_freq
        } else {
            sp.breath_freq
        };
        let breath = (self.time * breath_freq).sin();
        let (bounce_front, bounce_hind) = if let Some(feet) = &self.feet {
            let fl = (feet[0].wy - self.paw_y).max(feet[1].wy - self.paw_y);
            let hl = (feet[2].wy - self.paw_y).max(feet[3].wy - self.paw_y);
            (fl * 0.14, hl * 0.12)
        } else {
            (0.0, 0.0)
        };

        let (_cycle_sec, _height, _pitch_amp, susp_crouch, susp_lead_lag, _flight_duty, _crouch_end, _flight_end, susp_stride, susp_spine_flex) =
            self.resolve_suspension_params(self.hop_is_bound_style);
        let mut hip_x_off = 0.0;
        let mut hip_y_off = -self.run_blend * 0.025;
        let mut chest_x_off = 0.0;
        let mut chest_y_off = -self.run_blend * 0.025;
        let mut head_x_off = self.run_blend * 0.03;
        let mut head_y_off = -self.run_blend * 0.03;
        let mut waist_arch_delta = 0.0;
        if self.hop_active {
            if self.hop_is_bound_style {
                let ext = ((self.hop_cycle - 0.44) * std::f64::consts::TAU).cos();
                let crouch_drop = if self.hop_cycle < 0.26 {
                    ((self.hop_cycle / 0.26) * std::f64::consts::PI).sin()
                } else {
                    0.0
                };
                let flex_mag = (susp_spine_flex * 1.15).max(0.11);
                hip_x_off = -ext * flex_mag * 0.55;
                chest_x_off = ext * flex_mag * 0.62;
                head_x_off += ext * flex_mag * 0.72;
                hip_y_off -= crouch_drop * susp_crouch;
                chest_y_off -= crouch_drop * susp_crouch * 0.55;
                waist_arch_delta = -ext * flex_mag * 0.6;
            } else {
                let phase_ang = (self.hop_cycle - 0.46) * std::f64::consts::TAU;
                let ext = phase_ang.cos();
                let rock = phase_ang.sin();
                let flex_mag = (susp_spine_flex * 1.25).max(0.09);
                hip_x_off = -ext * flex_mag * 0.68;
                chest_x_off = ext * flex_mag * 0.72;
                head_x_off += ext * flex_mag * 0.85;
                hip_y_off = rock * 0.042 - self.run_blend * 0.032;
                chest_y_off = -rock * 0.042 - self.run_blend * 0.032;
                head_y_off = -rock * 0.014 - self.run_blend * 0.045;
                waist_arch_delta = -ext * flex_mag * 0.65;
            }
        }
        let mut hip_x = sp.hip[0] + hip_x_off;
        let mut hip_y = sp.hip[1] + bounce_hind + hip_y_off;
        let mut chest_x = sp.chest[0] + chest_x_off;
        let mut chest_y = sp.chest[1] + bounce_front + chest_y_off;
        let mut head_x = sp.head[0] + head_x_off;
        let mut head_y = sp.head[1] + bounce_front * 0.85 + head_y_off + breath * sp.breath_amp;
        let mut head_pitch = self.look_pitch + sp.base_head_pitch - self.run_blend * 0.04;

        let poses = &self.spec.rig.poses;
        let blend_pose = |name: &str,
                          blend: f64,
                          hx: &mut f64,
                          hy: &mut f64,
                          cx: &mut f64,
                          cy: &mut f64,
                          hex: &mut f64,
                          hey: &mut f64,
                          hpitch: &mut f64| {
            if blend <= 0.001 {
                return;
            }
            let Some(t) = poses.get(name) else { return };
            let bob = t
                .bob_freq
                .map(|f| (self.time * f).sin() * t.bob_amp)
                .unwrap_or(0.0);
            if let Some(p) = t.hip {
                *hx = lerp(*hx, p[0], blend);
                *hy = lerp(*hy, p[1] + breath * 0.006, blend);
            }
            if let Some(p) = t.chest {
                *cx = lerp(*cx, p[0], blend);
                *cy = lerp(*cy, p[1] + breath * 0.006, blend);
            }
            if let Some(p) = t.head {
                *hex = lerp(*hex, p[0], blend);
                *hey = lerp(*hey, p[1] + bob + breath * 0.005, blend);
            }
            if let Some(pitch) = t.head_pitch {
                *hpitch = lerp(*hpitch, pitch + bob * 1.4, blend);
            }
        };

        blend_pose("sit", self.sit_blend, &mut hip_x, &mut hip_y, &mut chest_x, &mut chest_y, &mut head_x, &mut head_y, &mut head_pitch);
        blend_pose("nap", self.nap_blend, &mut hip_x, &mut hip_y, &mut chest_x, &mut chest_y, &mut head_x, &mut head_y, &mut head_pitch);
        blend_pose("sniff", self.sniff_blend, &mut hip_x, &mut hip_y, &mut chest_x, &mut chest_y, &mut head_x, &mut head_y, &mut head_pitch);
        blend_pose("dip", self.dip_blend, &mut hip_x, &mut hip_y, &mut chest_x, &mut chest_y, &mut head_x, &mut head_y, &mut head_pitch);
        blend_pose("stretch", self.stretch_blend, &mut hip_x, &mut hip_y, &mut chest_x, &mut chest_y, &mut head_x, &mut head_y, &mut head_pitch);
        blend_pose("stalk", self.stalk_blend, &mut hip_x, &mut hip_y, &mut chest_x, &mut chest_y, &mut head_x, &mut head_y, &mut head_pitch);

        let bend = self.spine_bend;
        let mut hip_z = bend * sp.bend_hip_z;
        let mut waist_z = bend * sp.bend_waist_z;
        let mut chest_z = bend * sp.bend_chest_z;
        let mut head_z = bend * sp.bend_head_z;

        let swim_spec = &self.spec.rig.swim;
        let aq = &self.spec.rig.aquatic;
        let undulate_phase = self.undulate_phase_acc;
        if self.spec.locomotion == LocomotionKind::Swim {
            if let Some(sw) = swim_spec {
                let amp = sw.undulate_amp * (0.45 + self.speed.min(1.2) * 0.6);
                hip_z += (undulate_phase - 0.9).sin() * amp;
                waist_z += (undulate_phase - 0.3).sin() * amp * 0.7;
                chest_z += (undulate_phase + 0.3).sin() * amp * 0.4;
                head_z += (undulate_phase + 0.8).sin() * amp * 0.25;
            }
        } else if let (Some(aq_s), true) = (aq.as_ref(), self.swim_blend > 0.01) {
            if let Some(sp_pose) = &aq_s.swim_pose {
                if let Some(p) = sp_pose.hip {
                    hip_x = lerp(hip_x, p[0], self.swim_blend);
                    hip_y = lerp(hip_y, p[1], self.swim_blend);
                }
                if let Some(p) = sp_pose.chest {
                    chest_x = lerp(chest_x, p[0], self.swim_blend);
                    chest_y = lerp(chest_y, p[1], self.swim_blend);
                }
                if let Some(p) = sp_pose.head {
                    head_x = lerp(head_x, p[0], self.swim_blend);
                    head_y = lerp(head_y, p[1], self.swim_blend);
                }
                if let Some(pitch) = sp_pose.head_pitch {
                    head_pitch = lerp(head_pitch, pitch, self.swim_blend);
                }
            }
            let amp = aq_s.undulate_amp * self.swim_blend * (0.45 + self.speed.min(1.2) * 0.55);
            hip_z += (undulate_phase - 0.9).sin() * amp;
            waist_z += (undulate_phase - 0.3).sin() * amp * 0.7;
            chest_z += (undulate_phase + 0.3).sin() * amp * 0.4;
            head_z += (undulate_phase + 0.8).sin() * amp * 0.25;
        }

        let hip = v3(hip_x, hip_y, hip_z);
        let chest = v3(chest_x, chest_y, chest_z);
        let head = v3(head_x, head_y, head_z);
        let waist = v3(
            (hip_x + chest_x) * 0.5,
            (hip_y + chest_y) * 0.5 + sp.waist_arch + waist_arch_delta
                - self.nap_blend * 0.01
                - self.stretch_blend * 0.015
                - self.stalk_blend * 0.02,
            waist_z,
        );
        let neck_mid = v3(
            lerp(chest_x, head_x, sp.neck_t),
            lerp(chest_y, head_y, sp.neck_t),
            lerp(chest_z, head_z, sp.neck_t),
        );

        let ear_tilt = 0.06
            + if self.ball_phase == BallPhase::Alert { 0.14 } else { 0.0 }
            + self.stalk_blend * 0.12
            - self.run_blend * 0.24
            - self.stretch_blend * 0.2
            - self.nap_blend * 0.2
            - if self.hop_active { 0.16 } else { 0.0 }
            + if self.pet_timer > 0.0 { -0.14 } else { 0.0 };
        let ear_twitch = if self.ear_twitch_timer < 0.14 {
            (self.ear_twitch_timer * 42.0).sin() * 0.18
        } else {
            0.0
        };

        let tail_base = v3(
            hip_x + sp.tail_base_offset[0],
            hip_y + sp.tail_base_offset[1] - self.sit_blend * 0.02 + self.stretch_blend * 0.03,
            hip_z - bend * 0.05,
        );
        let wag_amp = (1.0 - self.nap_blend * 0.9)
            * (0.05 + self.wag_boost * 0.24 + if self.pet_timer > 0.0 { 0.2 } else { 0.0 });
        let tail_wag = self.tail_wag_phase.sin() * wag_amp - bend * 0.32;
        let tail_ov = self.spec.variants.get(&self.variant).and_then(|v| v.tail_override.as_ref());
        let tail_base_pitch = tail_ov.and_then(|o| o.base_pitch).unwrap_or(self.spec.tail.base_pitch);
        let tail_nap_curl = tail_ov.and_then(|o| o.nap_curl).unwrap_or(self.spec.tail.nap_curl);
        let tail_base_lift = tail_ov.and_then(|o| o.base_lift).unwrap_or(self.spec.tail.base_lift);
        let tail_pitch = tail_base_pitch
            + self.sniff_blend * 0.12
            + self.stretch_blend * 0.14
            - self.nap_blend * 0.5;
        let tail_curl = lerp(1.0 + self.wag_boost * 0.04, tail_nap_curl, self.nap_blend);
        let tail_lift = clamp(
            tail_base_lift
                + self.wag_boost * 0.22
                - self.run_blend * 0.48
                - self.stretch_blend * 0.28
                - self.sit_blend * 0.72
                - self.stalk_blend * 0.55
                - self.nap_blend * 0.8,
            0.08,
            1.12,
        );
        let tail_sway = self.tail_sway_phase.sin() * (1.0 - self.nap_blend * 0.88) * 0.065;

        let (mut front_right, mut front_left, mut hind_right, mut hind_left) = (None, None, None, None);
        if let (Some(feet), Some(q)) = (&self.feet, &self.spec.rig.quadruped) {
            let ch = self.heading.cos();
            let sh = self.heading.sin();
            let foot_local = |idx: usize, is_front: bool, z_sign: f64| -> V3 {
                let f = feet[idx];
                if self.hop_active {
                    let s = susp_stride;
                    let lx;
                    let mut ly = self.paw_y;
                    if self.hop_is_bound_style {
                        let lag = susp_lead_lag;
                        let strike_t = match idx {
                            2 => 0.0,
                            3 => lag * 0.5,
                            0 => 0.62,
                            _ => 0.62 + lag,
                        };
                        let t_leg = (self.hop_cycle - strike_t + 1.0) % 1.0;
                        if !is_front {
                            if t_leg < 0.28 {
                                let p = t_leg / 0.28;
                                lx = f.sock_x + lerp(0.22 * s, -0.22 * s, p);
                            } else {
                                let p = (t_leg - 0.28) / 0.72;
                                if p < 0.42 {
                                    let q = p / 0.42;
                                    lx = f.sock_x + lerp(-0.22 * s, -0.24 * s, q);
                                    ly = self.paw_y + lerp(0.03, 0.1, q);
                                } else {
                                    let q = (p - 0.42) / 0.58;
                                    let sw = q * q * (3.0 - 2.0 * q);
                                    lx = f.sock_x + lerp(-0.24 * s, 0.22 * s, sw);
                                    ly = self.paw_y + ((1.0 - q) * std::f64::consts::PI * 0.85).sin() * 0.11;
                                }
                            }
                        } else if t_leg < 0.3 {
                            let p = t_leg / 0.3;
                            lx = f.sock_x + lerp(0.24 * s, -0.08 * s, p);
                        } else {
                            let p = (t_leg - 0.3) / 0.7;
                            let sw = p * p * (3.0 - 2.0 * p);
                            lx = f.sock_x + lerp(-0.08 * s, 0.24 * s, sw);
                            ly = self.paw_y + (p * std::f64::consts::PI).sin() * 0.14;
                        }
                    } else {
                        let lag = clamp(susp_lead_lag, 0.06, 0.18);
                        let strike_t = match idx {
                            2 => 0.0,
                            3 => lag,
                            1 => 0.48,
                            _ => 0.48 + lag,
                        };
                        let t_leg = (self.hop_cycle - strike_t + 1.0) % 1.0;
                        let stance_duty = 0.36;
                        let fwd_reach = 0.28 * s;
                        let back_push = if is_front { -0.26 * s } else { -0.25 * s };
                        if t_leg < stance_duty {
                            let p = t_leg / stance_duty;
                            lx = f.sock_x + lerp(fwd_reach, back_push, p);
                        } else {
                            let p = (t_leg - stance_duty) / (1.0 - stance_duty);
                            let sw = p * p * (3.0 - 2.0 * p);
                            lx = f.sock_x + lerp(back_push, fwd_reach, sw);
                            ly = self.paw_y + (p.powf(0.85) * std::f64::consts::PI).sin() * if is_front { 0.16 } else { 0.14 };
                        }
                    }
                    return v3(lx + z_sign * 0.008, ly, f.sock_z);
                }
                if matches!(self.perch_phase, PerchPhase::JumpingUp | PerchPhase::JumpingDown) {
                    let t = self.perch_jump_t;
                    let tuck_x = if is_front {
                        lerp(-0.04, 0.16, t)
                    } else {
                        lerp(0.1, -0.14, (t * std::f64::consts::PI).sin())
                    };
                    let lift_y = (t * std::f64::consts::PI).sin() * 0.1;
                    return v3(f.sock_x + tuck_x + z_sign * 0.008, self.paw_y + lift_y, f.sock_z);
                }
                let dwx = f.wx - self.world_x;
                let dwz = f.wz - self.world_z;
                let mut lx = dwx * ch + dwz * sh;
                let mut lz = -dwx * sh + dwz * ch;
                let mut ly = f.wy;
                if self.sit_blend > 0.001 {
                    let sx = if is_front { q.sit_front_x } else { q.sit_hind_x } + z_sign * 0.012;
                    lx = lerp(lx, sx, self.sit_blend);
                    ly = lerp(ly, self.paw_y, self.sit_blend);
                    lz = lerp(lz, f.sock_z, self.sit_blend);
                }
                if self.nap_blend > 0.001 {
                    let nx = if is_front {
                        q.nap_front_x + z_sign * 0.02
                    } else {
                        q.nap_hind_x
                    };
                    lx = lerp(lx, nx, self.nap_blend);
                    ly = lerp(ly, self.paw_y + 0.01, self.nap_blend);
                    lz = lerp(lz, f.sock_z, self.nap_blend);
                }
                if self.stretch_blend > 0.001 {
                    let stx = if is_front { q.stretch_front_x } else { q.stretch_hind_x } + z_sign * 0.015;
                    lx = lerp(lx, stx, self.stretch_blend);
                    ly = lerp(ly, self.paw_y, self.stretch_blend);
                    lz = lerp(lz, f.sock_z, self.stretch_blend);
                }
                if self.jump_offset > 0.02 {
                    ly += (self.jump_offset * 0.2).min(0.11);
                    lx += if is_front { 0.05 } else { -0.05 } * (self.jump_offset * 2.0).min(1.0);
                }
                v3(lx, ly, lz)
            };

            let fr_t = foot_local(0, true, 1.0);
            let fl_t = foot_local(1, true, -1.0);
            let hr_t = foot_local(2, false, 1.0);
            let hl_t = foot_local(3, false, -1.0);
            let rest_gate = 1.0 - self.sit_blend.max(self.nap_blend).max(self.stretch_blend);
            let fr_pro = clamp((fr_t.x - (chest_x + 0.07)) * 0.2, -0.032, 0.048) * rest_gate;
            let fl_pro = clamp((fl_t.x - (chest_x + 0.07)) * 0.2, -0.032, 0.048) * rest_gate;
            let hr_pro = clamp((hr_t.x - hip_x) * 0.14, -0.025, 0.03) * rest_gate;
            let hl_pro = clamp((hl_t.x - hip_x) * 0.14, -0.025, 0.03) * rest_gate;

            let fo = q.front_root_offset;
            let ho = q.hind_root_offset;
            let fr_root = v3(chest_x + fo[0] + fr_pro, chest_y + fo[1], chest_z + fo[2]);
            let fl_root = v3(chest_x + fo[0] + fl_pro, chest_y + fo[1], chest_z - fo[2]);
            let hr_root = v3(hip_x + ho[0] + hr_pro, hip_y + ho[1], hip_z + ho[2]);
            let hl_root = v3(hip_x + ho[0] + hl_pro, hip_y + ho[1], hip_z - ho[2]);

            let (r0, m0, p0) = solve2(fr_root, fr_t, q.front_lengths[0], q.front_lengths[1], q.front_min_mid_y, self.paw_y);
            let (r1, m1, p1) = solve2(fl_root, fl_t, q.front_lengths[0], q.front_lengths[1], q.front_min_mid_y, self.paw_y);
            front_right = Some(FrontLeg { root: r0, elbow: m0, paw: p0 });
            front_left = Some(FrontLeg { root: r1, elbow: m1, paw: p1 });
            hind_right = Some(solve_canine_hind_leg(
                hr_root,
                hr_t,
                self.sit_blend,
                self.nap_blend,
                self.paw_y,
                q.hind_lengths.femur_stand,
                q.hind_lengths.femur_fold,
                q.hind_lengths.tibia,
                q.hind_lengths.metatarsal,
            ));
            hind_left = Some(solve_canine_hind_leg(
                hl_root,
                hl_t,
                self.sit_blend,
                self.nap_blend,
                self.paw_y,
                q.hind_lengths.femur_stand,
                q.hind_lengths.femur_fold,
                q.hind_lengths.tibia,
                q.hind_lengths.metatarsal,
            ));
        }

        let (mut biped_right, mut biped_left, mut wing_right, mut wing_left) = (None, None, None, None);
        let mut roll_angle = 0.0;

        if self.spec.locomotion == LocomotionKind::Biped {
            if let Some(bp) = &self.spec.rig.biped {
                let walk_gate = 1.0 - self.swim_blend;
                let moving_mix = clamp(self.speed / 0.35, 0.0, 1.0) * (1.0 - self.sit_blend.max(self.nap_blend));
                let ang = self.gait_phase * std::f64::consts::TAU;
                let p_r = ang.sin();
                let p_l = -p_r;
                let stride = bp.step_stride * 0.5 * moving_mix;
                let lift_r = ang.cos().max(0.0) * bp.step_lift * moving_mix;
                let lift_l = (-ang.cos()).max(0.0) * bp.step_lift * moving_mix;
                roll_angle = ang.sin() * bp.waddle_roll * moving_mix * walk_gate;

                let h_r = v3(hip_x + bp.hip_offset[0], hip_y + bp.hip_offset[1], hip_z + bp.stance_z);
                let h_l = v3(hip_x + bp.hip_offset[0], hip_y + bp.hip_offset[1], hip_z - bp.stance_z);
                let mut paw_r = v3(h_r.x + p_r * stride, self.paw_y + lift_r, bp.stance_z);
                let mut paw_l = v3(h_l.x + p_l * stride, self.paw_y + lift_l, -bp.stance_z);
                if let Some(aq_s) = aq.as_ref() {
                    if aq_s.trail_legs && self.swim_blend > 0.01 {
                        let kick = (self.time * 7.2).sin() * 0.045 * clamp(self.speed, 0.25, 1.4);
                        let sr = v3(h_r.x - 0.18 + kick * 0.4, (h_r.y - 0.025 + kick).max(self.paw_y), h_r.z * 0.85);
                        let sl = v3(h_l.x - 0.18 - kick * 0.4, (h_l.y - 0.025 - kick).max(self.paw_y), h_l.z * 0.85);
                        paw_r = v3(lerp(paw_r.x, sr.x, self.swim_blend), lerp(paw_r.y, sr.y, self.swim_blend), lerp(paw_r.z, sr.z, self.swim_blend));
                        paw_l = v3(lerp(paw_l.x, sl.x, self.swim_blend), lerp(paw_l.y, sl.y, self.swim_blend), lerp(paw_l.z, sl.z, self.swim_blend));
                    }
                }
                biped_right = Some(BipedLegPose { hip: h_r, paw: paw_r });
                biped_left = Some(BipedLegPose { hip: h_l, paw: paw_l });
                if let Some(w) = &bp.wing {
                    let excited = self.pet_timer > 0.0
                        || self.ball_phase != BallPhase::Idle
                        || self.stretch_blend > 0.4
                        || self.jump_offset > 0.02;
                    let amp = w.flap_amp
                        * if excited { 1.45 } else { 0.25 + moving_mix * 0.45 }
                        * (1.0 - self.nap_blend * 0.9);
                    let walk_flap = (self.time * w.flap_freq).sin() * amp;
                    let st_freq = aq.as_ref().map(|a| a.wing_stroke_freq).unwrap_or(6.4);
                    let st_amp = aq.as_ref().map(|a| a.wing_stroke_amp).unwrap_or(0.3);
                    let st_y = (self.time * st_freq).sin() * st_amp;
                    let st_fwd = (self.time * st_freq).cos() * 0.08;
                    let tip_x = lerp(chest_x + w.tip_offset[0], chest_x + st_fwd, self.swim_blend);
                    let tip_y = lerp(chest_y + w.tip_offset[1] + walk_flap, chest_y + 0.02 + st_y, self.swim_blend);
                    let tip_z_mag = lerp(w.tip_offset[2] + walk_flap.abs() * 0.35, w.root_offset[2] + 0.2 + st_y.abs() * 0.25, self.swim_blend);
                    wing_right = Some(WingPose {
                        root: v3(chest_x + w.root_offset[0], chest_y + w.root_offset[1], chest_z + w.root_offset[2]),
                        tip: v3(tip_x, tip_y, chest_z + tip_z_mag),
                        ra: w.ra,
                        rb: w.rb,
                    });
                    wing_left = Some(WingPose {
                        root: v3(chest_x + w.root_offset[0], chest_y + w.root_offset[1], chest_z - w.root_offset[2]),
                        tip: v3(tip_x, tip_y, chest_z - tip_z_mag),
                        ra: w.ra,
                        rb: w.rb,
                    });
                }
            }
        }

        if self.spec.locomotion == LocomotionKind::Hover {
            if let Some(hov) = &self.spec.rig.hover {
                if let Some(w) = &hov.wing {
                    let takeoff_boost = if self.wing_fold_blend < 0.4 && self.air_lift_norm < hov.flight_min * 0.72 {
                        1.28
                    } else {
                        1.0
                    };
                    let gate = (1.0 - self.wing_fold_blend) * (1.0 - self.glide_blend * 0.78);
                    let flap = (self.time * hov.wing_flap_freq * takeoff_boost).sin() * hov.wing_flap_amp * gate;
                    let tip_rb = lerp(w.rb, w.ra * 0.65, self.wing_fold_blend);
                    let (fold_x, fold_y, fold_z) = if let Some(ft) = hov.folded_wing_tip {
                        (ft[0], chest_y + ft[1], ft[2])
                    } else {
                        (-0.11, hip_y - 0.01, w.root_offset[2] + 0.028)
                    };
                    wing_right = Some(WingPose {
                        root: v3(chest_x + w.root_offset[0], chest_y + w.root_offset[1], chest_z + w.root_offset[2]),
                        tip: v3(
                            chest_x + lerp(w.tip_offset[0], fold_x, self.wing_fold_blend),
                            lerp(chest_y + w.tip_offset[1] + flap, fold_y, self.wing_fold_blend),
                            chest_z + lerp(w.tip_offset[2], fold_z, self.wing_fold_blend),
                        ),
                        ra: w.ra,
                        rb: tip_rb,
                    });
                    wing_left = Some(WingPose {
                        root: v3(chest_x + w.root_offset[0], chest_y + w.root_offset[1], chest_z - w.root_offset[2]),
                        tip: v3(
                            chest_x + lerp(w.tip_offset[0], fold_x, self.wing_fold_blend),
                            lerp(chest_y + w.tip_offset[1] + flap, fold_y, self.wing_fold_blend),
                            chest_z - lerp(w.tip_offset[2], fold_z, self.wing_fold_blend),
                        ),
                        ra: w.ra,
                        rb: tip_rb,
                    });
                }
                if let Some(pl) = &hov.perch_legs {
                    let tuck = clamp(self.air_lift_norm / 0.12, 0.0, 1.0) * (1.0 - self.sit_blend);
                    let leg_z = pl.stance_z * lerp(1.0, 0.85, tuck);
                    let foot_y = lerp(self.paw_y, hip_y + pl.hip_offset[1] - 0.04, tuck * 0.65);
                    let foot_x = hip_x + pl.hip_offset[0] - 0.07 * tuck;
                    biped_right = Some(BipedLegPose {
                        hip: v3(hip_x + pl.hip_offset[0], hip_y + pl.hip_offset[1], hip_z + pl.stance_z),
                        paw: v3(foot_x, foot_y, leg_z),
                    });
                    biped_left = Some(BipedLegPose {
                        hip: v3(hip_x + pl.hip_offset[0], hip_y + pl.hip_offset[1], hip_z - pl.stance_z),
                        paw: v3(foot_x, foot_y, -leg_z),
                    });
                }
            }
        }

        let altitude_y = match self.spec.locomotion {
            LocomotionKind::Hover => self
                .spec
                .rig
                .hover
                .as_ref()
                .filter(|_| self.air_lift_norm > 0.02)
                .map(|hv| (self.time * hv.bob_freq).sin() * hv.bob_amp * (1.0 - self.wing_fold_blend))
                .unwrap_or(0.0),
            _ => 0.0,
        };

        let is_happy_eye = !(self.nap_blend > 0.55)
            && (self.pet_timer > 0.1
                || self.ball_phase == BallPhase::Presenting
                || self.stretch_blend > 0.55);
        let is_closed_eye = self.nap_blend > 0.55 || (!is_happy_eye && self.blink_duration > 0.0);
        let head_yaw = clamp(self.look_yaw + bend * sp.head_yaw_scale, -0.72, 0.72);

        DataAnimalPose {
            heading: self.heading,
            spine_bend: bend,
            hip,
            waist,
            chest,
            neck_mid,
            head,
            head_pitch,
            head_yaw,
            ear_tilt,
            ear_twitch,
            tail_base,
            tail_pitch,
            tail_wag,
            tail_curl,
            tail_lift,
            tail_sway,
            tail_curl_floor: self.nap_blend,
            undulate_phase,
            roll_angle: roll_angle + self.bank_roll,
            front_right,
            front_left,
            hind_right,
            hind_left,
            biped_right,
            biped_left,
            wing_right,
            wing_left,
            is_happy_eye,
            is_closed_eye,
            tongue_amount: self.smooth_tongue,
            nap_blend: self.nap_blend,
            sit_blend: self.sit_blend,
            run_blend: self.run_blend,
            altitude_y,
            body_pitch: self.body_pitch,
        }
    }
    #[cfg(test)]
    pub(crate) fn debug_motion_state(&self) -> (bool, f64, f64, f64, f64) {
        (
            self.hop_active,
            self.jump_offset,
            self.swim_y_norm,
            self.air_lift_norm,
            self.wing_fold_blend,
        )
    }
}

fn normalize_behavior(spec: &AnimalSpecV1, b: Option<&str>) -> String {
    let raw = match b {
        Some("kyohi") => Some("stretch"),
        other => other,
    };
    let def = &spec.behavior.default_behavior;
    let Some(s) = raw else {
        return def.clone();
    };
    if spec.behavior.supported.iter().any(|x| x == s) {
        return s.to_string();
    }
    if matches!(s, "trot" | "zoomies" | "sit" | "nap" | "sniff" | "hop" | "stretch") {
        return s.to_string();
    }
    def.clone()
}

impl CharacterActor for DataCharacterActor {
    fn id(&self) -> usize {
        self.id
    }

    fn species(&self) -> &str {
        &self.spec.id
    }

    fn variant(&self) -> &str {
        &self.variant
    }

    fn set_variant(&mut self, variant: &str) {
        if self.spec.variants.contains_key(variant) {
            self.variant = variant.to_string();
        }
    }

    fn x(&self) -> f64 {
        self.x
    }

    fn z(&self) -> f64 {
        self.z
    }

    fn heading(&self) -> f64 {
        self.heading
    }

    fn speed(&self) -> f64 {
        self.speed
    }

    fn size(&self) -> f64 {
        self.effective_size()
    }

    fn is_visitor(&self) -> bool {
        self.is_visitor
    }

    fn set_visitor(&mut self, is_visitor: bool) {
        self.is_visitor = is_visitor;
    }

    fn play_mode(&self) -> PlayMode {
        self.play_mode
    }

    fn active_perch_id(&self) -> Option<&str> {
        self.active_perch_id.as_deref()
    }

    fn ignore_overlap(&self) -> bool {
        self.play_mode == PlayMode::Leave || (self.is_visitor && !self.visitor_entered)
    }

    fn apply_seed(&mut self, seed: u32) {
        self.rng_seed = seed.wrapping_mul(2_654_435_761).max(1);
    }

    fn set_actor_time(&mut self, t: f64) {
        self.time = t;
    }

    fn set_behavior_still(&mut self, behavior: &str) {
        self.behavior = normalize_behavior(&self.spec, Some(behavior));
        self.snap_still();
    }

    fn snap_still(&mut self) {
        self.sit_blend = if self.behavior == "sit" { 1.0 } else { 0.0 };
        self.nap_blend = if self.behavior == "nap" { 1.0 } else { 0.0 };
        self.sniff_blend = if self.behavior == "sniff" { 1.0 } else { 0.0 };
        self.stretch_blend = if self.behavior == "stretch" || self.behavior == "kyohi" {
            1.0
        } else {
            0.0
        };
        self.run_blend = if self.behavior == "zoomies" { 1.0 } else { 0.0 };
        self.smooth_tongue = if self.behavior == "zoomies" { 1.0 } else { 0.0 };
        self.speed = if self.behavior == "zoomies" {
            self.spec.behavior.zoomies_speed
        } else if self.behavior == "trot"
            || (self.behavior == "hop" && self.spec.locomotion == LocomotionKind::Quadruped)
        {
            self.cruise_speed
        } else {
            0.0
        };
        self.bank_roll = 0.0;
        self.swim_vy = 0.0;
        self.air_vy = 0.0;
        self.glide_blend = 0.0;

        let moving_pose = matches!(self.behavior.as_str(), "trot" | "zoomies" | "hop");
        let (mode, thr) = self
            .spec
            .rig
            .quadruped
            .as_ref()
            .map(|q| (q.gait.mode, q.gait.gallop_threshold))
            .unwrap_or((QuadGaitMode::Walk, None));
        let gallop_snap = self.spec.locomotion == LocomotionKind::Quadruped
            && (mode == QuadGaitMode::Gallop || thr.is_some_and(|t| self.speed >= t));
        if moving_pose && (self.is_bound_mode() || gallop_snap) {
            self.hop_is_bound_style = self.is_bound_mode();
            let (_c_sec, h, pitch_amp, _cr, _ll, _f_duty, _c_end, _f_end, _st, _sf) =
                self.resolve_suspension_params(self.hop_is_bound_style);
            self.hop_active = true;
            self.hop_cycle = if self.hop_is_bound_style { 0.38 } else { 0.45 };
            self.jump_offset = if self.hop_is_bound_style { h * 0.85 } else { h * 0.78 };
            self.body_pitch = if self.hop_is_bound_style { pitch_amp * 0.25 } else { 0.03 };
        } else {
            self.hop_active = false;
            self.hop_is_bound_style = false;
            self.hop_cycle = 0.0;
            self.jump_offset = 0.0;
            self.body_pitch = 0.0;
        }

        if self.spec.locomotion == LocomotionKind::Hover {
            let can_perch = self.spec.rig.hover.as_ref().is_none_or(|h| h.can_perch);
            let (hy0, hy1) = self
                .spec
                .rig
                .hover
                .as_ref()
                .map(|h| (h.flight_min, h.flight_max))
                .unwrap_or((0.16, 0.44));
            if !can_perch || moving_pose {
                self.air_lift_norm = self.air_lift_norm.max((hy0 + hy1) * 0.55);
                self.target_air_lift = self.air_lift_norm;
                self.wing_fold_blend = 0.0;
            } else {
                self.air_lift_norm = 0.0;
                self.target_air_lift = 0.0;
                self.wing_fold_blend = 1.0;
            }
        } else if self.spec.locomotion == LocomotionKind::Swim {
            let (dy0, dy1) = self.resolve_swim_depth_range(None, None, None);
            if self.behavior == "nap" {
                self.swim_y_norm = clamp(dy1 - 0.05, dy0, dy1);
            } else {
                self.swim_y_norm = clamp(self.swim_y_norm, dy0, dy1);
            }
        }
        if let Some(feet) = &mut self.feet {
            let ch = self.heading.cos();
            let sh = self.heading.sin();
            let offsets = if self.behavior == "trot" || self.behavior == "zoomies" {
                [0.08, -0.05, -0.06, 0.08]
            } else {
                [0.02, -0.02, -0.02, 0.02]
            };
            for i in 0..4 {
                let lx = feet[i].sock_x + offsets[i];
                feet[i].wx = self.world_x + lx * ch - feet[i].sock_z * sh;
                feet[i].wz = self.world_z + lx * sh + feet[i].sock_z * ch;
                feet[i].wy = if i == 1 && self.behavior == "trot" {
                    self.paw_y + 0.04
                } else {
                    self.paw_y
                };
                feet[i].step = 1.0;
            }
        }
    }

    fn bounds(&self, viewport: &Viewport, space: &dyn SceneSpace) -> ActorBounds {
        let scale_px = space.actor_scale_px(viewport.css_w, viewport.css_h, self.z, self.effective_size());
        let base_y = self.compute_base_screen_y(scale_px, viewport.css_h, space);
        let lift_px = self.compute_screen_lift_px(base_y, viewport.css_h);
        let jump_px = if self.spec.locomotion == LocomotionKind::Swim || self.swim_blend > 0.5 {
            0.0
        } else {
            self.jump_offset * scale_px * 0.4
        };
        ActorBounds {
            screen_x: self.x * viewport.css_w,
            ground_y: base_y,
            center_y: base_y - lift_px - jump_px - scale_px * 0.44,
            scale_px,
            hit_radius_px: scale_px * self.spec.bounds.hit_radius,
            overlap_radius_px: scale_px * self.spec.bounds.overlap_radius,
        }
    }

    fn apply_overlap_nudge(
        &mut self,
        dx_norm: f64,
        dz_norm: f64,
        viewport: &Viewport,
        space: &dyn SceneSpace,
    ) {
        if matches!(
            self.perch_phase,
            PerchPhase::Perched | PerchPhase::JumpingUp | PerchPhase::JumpingDown
        ) || (self.spec.locomotion == LocomotionKind::Hover
            && (self.support_lift_norm > 0.0 || self.air_lift_norm > 0.08))
        {
            return;
        }
        let yard_w = viewport.css_w.max(1.0);
        let yard_h = (viewport.css_h * (space.floor_bottom_y() - space.horizon_y()).max(0.05)).max(1.0);
        let s = space.actor_scale_px(viewport.css_w, viewport.css_h, self.z, self.effective_size());
        let z_slope = space.z_slope(self.z);
        let m_x = clamp((s * 0.34) / yard_w, 0.05, 0.16);
        let (z_min, z_max) = self.resolve_terrain_z_bounds(Some(space));
        let prev_x = self.x;
        let prev_z = self.z;
        self.x = clamp(self.x + dx_norm, m_x, 1.0 - m_x);
        self.z = clamp(self.z + dz_norm, z_min, z_max);
        self.world_x += ((self.x - prev_x) * yard_w) / s.max(1.0);
        self.world_z += ((self.z - prev_z) * yard_h * z_slope) / (s * 0.8).max(1.0);
    }

    fn prop_attach(
        &self,
        prop_kind: &str,
        viewport: &Viewport,
        space: &dyn SceneSpace,
    ) -> Option<(f64, f64, f64)> {
        if prop_kind != "ball" {
            return None;
        }
        let s = space.actor_scale_px(viewport.css_w, viewport.css_h, self.z, self.effective_size());
        let pose = self.compute_pose();
        let ch = pose.heading.cos();
        let sh = pose.heading.sin();
        let yard_h = (viewport.css_h * (space.floor_bottom_y() - space.horizon_y()).max(0.05)).max(1.0);
        let mouth_x = pose.head.x + 0.25;
        let mouth_z = pose.head.z;
        let wx = mouth_x * ch - mouth_z * sh;
        let wz = mouth_x * sh + mouth_z * ch;
        Some((
            self.x + (wx * s) / viewport.css_w.max(1.0),
            self.z + (wz * 0.72 * s) / yard_h,
            ((pose.head.y - 0.05) * (s / viewport.css_h.max(1.0))).max(0.02),
        ))
    }

    fn on_event(&mut self, event: WorldEvent<'_>) {
        match event {
            WorldEvent::PropSpawned { day_phase } => {
                self.day_phase = day_phase.to_string();
                match self.spec.behavior.ball_reaction {
                    BallReaction::Fetch => {
                        self.ball_phase = BallPhase::Alert;
                        self.ball_timer = match day_phase {
                            "day" => 0.06,
                            "night" => 0.42,
                            _ => 0.16,
                        };
                        self.behavior = if day_phase == "day" { "zoomies" } else { "trot" }.to_string();
                        self.wag_boost = if day_phase == "day" { 0.95 } else { 0.65 };
                    }
                    BallReaction::Bat => {
                        self.ball_phase = BallPhase::Stalk;
                        self.ball_timer = 0.62;
                        self.behavior = "trot".to_string();
                        self.wag_boost = 0.7;
                    }
                    BallReaction::Curious => {
                        self.ball_phase = BallPhase::Alert;
                        self.ball_timer = 0.35;
                        self.behavior = "trot".to_string();
                    }
                    BallReaction::Flee => {
                        self.target_x = 0.2;
                        self.target_z = clamp(self.z, 0.2, 0.8);
                        self.set_behavior_timed("zoomies", 2.8);
                    }
                    BallReaction::Ignore => {}
                }
            }
            WorldEvent::Pet { particles, viewport, space } => {
                self.pet_timer = 2.6;
                self.wag_boost = 1.0;
                if self.behavior == "nap" {
                    self.set_behavior_timed("sit", 5.5);
                }
                let len = self.spec.behavior.pet_glyphs.len();
                let ch = if len == 0 {
                    '*'
                } else {
                    let r = self.next_rand();
                    let idx = ((r * len as f64).floor() as usize).min(len - 1);
                    self.spec.behavior.pet_glyphs[idx]
                };
                self.emit_spark(particles, viewport, space, ch);
            }
            WorldEvent::SetSocial(SocialDirective {
                mode,
                partner_id,
                sign,
                anchor_x,
                anchor_z,
                exit_x,
            }) => {
                self.play_mode = mode;
                self.play_partner_id = partner_id;
                self.play_sign = sign;
                self.play_anchor_x = anchor_x;
                self.play_anchor_z = anchor_z;
                self.exit_x = exit_x;
            }
        }
    }

    fn update(&mut self, ctx: &mut ActorUpdateContext<'_>) {
        let dt = ctx.dt;
        let viewport = ctx.viewport;
        let space = ctx.space;
        self.time += dt;
        self.day_phase = ctx.day_phase.to_string();
        self.pet_timer = (self.pet_timer - dt).max(0.0);
        self.wag_boost = (self.wag_boost - dt * 0.38).max(0.0);

        let scale_px = space.actor_scale_px(viewport.css_w, viewport.css_h, self.z, self.effective_size());
        self.last_scale_px = scale_px;
        self.last_css_h = viewport.css_h;
        let yard_w = viewport.css_w.max(1.0);
        let yard_h = (viewport.css_h * (space.floor_bottom_y() - space.horizon_y()).max(0.05)).max(1.0);
        let z_slope = space.z_slope(self.z);

        self.cached_water = space.water_zone().cloned();
        self.cached_perches.clear();
        self.cached_perches.extend_from_slice(space.perches());
        self.cached_space_y = (space.horizon_y(), space.floor_bottom_y(), space.perspective_pow());
        self.cached_peers.clear();
        for p in ctx.peers {
            self.cached_peers.push(CachedPeer {
                id: p.id,
                x: p.x,
                z: p.z,
                speed: p.speed,
                active_perch_id: p.active_perch_id.clone(),
                play_mode: p.play_mode,
            });
        }

        let in_water = space.is_point_in_water(self.x, self.z, self.time);
        if !self.water_depth_init {
            self.water_depth_init = true;
            if let Some(wz) = &self.cached_water {
                if wz.mode == WaterMode::Front && self.spec.locomotion == LocomotionKind::Swim && !in_water {
                    let shore_z = space.shore_z_at(self.x, self.time);
                    self.z = clamp(self.z.max(shore_z + 0.14), 0.12, 0.9);
                }
            }
            let in_w_now = space.is_point_in_water(self.x, self.z, self.time);
            self.prev_in_water = in_w_now;
            if self.spec.locomotion == LocomotionKind::Swim {
                let (dy0, dy1) = self.resolve_swim_depth_range(Some(space), Some(scale_px), Some(viewport.css_h));
                self.swim_y_norm = clamp(self.swim_y_norm, dy0, dy1);
                self.target_swim_y = clamp(self.target_swim_y, dy0, dy1);
            } else if self.has_aquatic_mode() {
                self.swim_blend = if in_w_now { 1.0 } else { 0.0 };
                if let Some(wz) = &self.cached_water {
                    if wz.mode == WaterMode::All {
                        self.swim_y_norm = clamp(self.swim_y_norm, wz.depth_range[0], wz.depth_range[1]);
                    }
                }
            }
        } else if self.has_aquatic_mode() {
            if in_water != self.prev_in_water && self.cached_water.as_ref().is_some_and(|w| w.mode == WaterMode::Front) {
                self.prev_in_water = in_water;
                let base_y = self.compute_base_screen_y(scale_px, viewport.css_h, space);
                for s in 0..4 {
                    let col_x = self.x * viewport.cols as f64 + (self.next_rand() - 0.5) * 3.0;
                    ctx.particles.push(Particle {
                        col_x,
                        row_y: base_y / viewport.cell_h.max(1.0),
                        ch: if s % 2 == 0 { '~' } else { '*' },
                        age: 0.0,
                        max_age: 0.5 + self.next_rand() * 0.25,
                        is_accent: false,
                    });
                }
            }
            let is_all = self.cached_water.as_ref().is_some_and(|w| w.mode == WaterMode::All);
            let want_swim = if in_water && (is_all || self.nap_blend < 0.72) {
                1.0
            } else {
                0.0
            };
            self.swim_blend = lerp(self.swim_blend, want_swim, 1.0 - (-6.5 * dt).exp());
        }

        self.pace_timer -= dt;
        if self.pace_timer <= 0.0 {
            self.pace_timer = 1.6 + self.next_rand() * 2.4;
            self.pace_mult = self.sample_pace_mult();
        }

        self.blink_timer -= dt;
        if self.blink_timer <= 0.0 {
            self.blink_duration = 0.14;
            self.blink_timer = 2.8 + self.next_rand() * 4.4;
        }
        if self.blink_duration > 0.0 {
            self.blink_duration = (self.blink_duration - dt).max(0.0);
        }

        self.ear_twitch_timer -= dt;
        if self.ear_twitch_timer <= 0.0 {
            self.ear_twitch_timer = 3.2 + self.next_rand() * 5.6;
        }

        if !self.hop_active && (self.jump_offset > 0.0 || self.jump_vel > 0.0) {
            self.jump_vel -= 5.2 * dt;
            self.jump_offset += self.jump_vel * dt;
            if self.jump_offset <= 0.0 {
                self.jump_offset = 0.0;
                self.jump_vel = 0.0;
            }
        }

        let mut desired_speed = 0.0;
        let mut desired_heading = self.heading;
        let mut has_steer_goal = false;
        let mut target_look_pitch = 0.0;
        let mut target_look_yaw = 0.0;
        let mut want_dip = 0.0;
        let mut want_stalk = 0.0;
        let mut min_turn_radius = self.spec.behavior.min_turn_radius;
        let ball_react = self.spec.behavior.ball_reaction;

        if (!ctx.ball.active || (ball_react == BallReaction::Bat && ctx.ball.caught_by.is_some()))
            && self.ball_phase != BallPhase::Idle
        {
            self.ball_phase = BallPhase::Idle;
        }
        if self.play_mode != PlayMode::None && self.ball_phase != BallPhase::Idle {
            self.ball_phase = BallPhase::Idle;
        }

        if ctx.ball.active && self.ball_phase != BallPhase::Idle {
            let dx_b = (ctx.ball.x - self.x) * yard_w;
            let dz_b = ((ctx.ball.z - self.z) * yard_h * z_slope) / 0.8;
            let dist_b = (dx_b * dx_b + dz_b * dz_b).sqrt();
            let angle_to_b = dz_b.atan2(dx_b);
            target_look_yaw = clamp(angle_diff(angle_to_b, self.heading) * 0.72, -0.62, 0.62);
            target_look_pitch = clamp(ctx.ball.h * 1.8 - 0.12, -0.35, 0.42);

            match self.ball_phase {
                BallPhase::Alert | BallPhase::Stalk => {
                    self.ball_timer -= dt;
                    want_stalk = if self.ball_phase == BallPhase::Stalk { 1.0 } else { 0.0 };
                    desired_heading = angle_to_b;
                    has_steer_goal = true;
                    if self.ball_timer <= 0.0 {
                        self.ball_phase = BallPhase::Chasing;
                    }
                }
                BallPhase::Chasing => {
                    min_turn_radius = 0.56;
                    let pred_x = clamp(ctx.ball.x + ctx.ball.vx * 0.22, 0.08, 0.92);
                    let pred_z = clamp(ctx.ball.z + ctx.ball.vz * 0.22, 0.1, 0.92);
                    let pdx = (pred_x - self.x) * yard_w;
                    let pdz = ((pred_z - self.z) * yard_h * z_slope) / 0.8;
                    let p_dist = (pdx * pdx + pdz * pdz).sqrt();
                    desired_heading = pdz.atan2(pdx);
                    has_steer_goal = true;

                    if ball_react == BallReaction::Curious {
                        if dist_b < scale_px * 0.85 {
                            self.jump_vel = 0.85;
                            let vch = self.spec.behavior.voice_glyph;
                            self.emit_spark(ctx.particles, viewport, space, vch);
                            self.ball_phase = BallPhase::Admire;
                            self.ball_timer = 2.6;
                            self.behavior = "sit".to_string();
                        } else {
                            desired_speed = self.cruise_speed * 1.1;
                            self.behavior = "trot".to_string();
                        }
                    } else if dist_b < scale_px * 0.44 && ctx.ball.h < 0.14 {
                        if ball_react == BallReaction::Bat {
                            self.jump_vel = 0.92;
                            let ka = self.heading + (self.next_rand() - 0.5) * 0.95;
                            ctx.ball.kick(ka.cos() * 0.78, ka.sin() * 0.65, 0.42);
                            let vch = self.spec.behavior.voice_glyph;
                            self.emit_spark(ctx.particles, viewport, space, vch);
                            self.ball_phase = BallPhase::Admire;
                            self.ball_timer = 2.0;
                            self.behavior = "sit".to_string();
                        } else {
                            self.ball_phase = BallPhase::Pickup;
                            self.ball_timer = 0.26;
                        }
                    } else {
                        let brake = clamp(p_dist / scale_px.max(1.0), 0.38, 1.0);
                        desired_speed = if p_dist > scale_px * 0.85 {
                            self.spec.behavior.zoomies_speed
                        } else {
                            1.25
                        } * brake;
                        self.behavior = if desired_speed > 1.28 { "zoomies" } else { "trot" }.to_string();
                    }
                }
                BallPhase::Pickup => {
                    self.ball_timer -= dt;
                    want_dip = 1.0;
                    self.behavior = "trot".to_string();
                    target_look_pitch = -0.52;
                    if self.ball_timer <= 0.1 && ctx.ball.caught_by.is_none() {
                        ctx.ball.caught_by = Some(self.id);
                        ctx.ball.presented = false;
                        ctx.ball.age = 0.0;
                        self.wag_boost = 0.9;
                    }
                    if self.ball_timer <= 0.0 {
                        self.ball_phase = BallPhase::Returning;
                        self.target_x = 0.5;
                        self.target_z = 0.72;
                    }
                }
                BallPhase::Returning => {
                    min_turn_radius = 0.72;
                    let rdx = (self.target_x - self.x) * yard_w;
                    let rdz = ((self.target_z - self.z) * yard_h * z_slope) / 0.8;
                    let r_dist = (rdx * rdx + rdz * rdz).sqrt();
                    if r_dist < scale_px * 0.4 {
                        self.ball_phase = BallPhase::Presenting;
                        self.ball_timer = 4.6;
                        self.behavior = "sit".to_string();
                        if ctx.ball.caught_by == Some(self.id) {
                            ctx.ball.caught_by = None;
                            ctx.ball.presented = true;
                            ctx.ball.age = 0.0;
                            let drop_x = (scale_px * 0.34) / yard_w;
                            let drop_z = (scale_px * 0.34 * 0.8) / (yard_h * z_slope);
                            ctx.ball.x = clamp(self.x + self.heading.cos() * drop_x, 0.1, 0.9);
                            ctx.ball.z = clamp(self.z + self.heading.sin() * drop_z, 0.14, 0.92);
                            ctx.ball.h = 0.08;
                            ctx.ball.vx = self.heading.cos() * 0.025;
                            ctx.ball.vz = self.heading.sin() * 0.025;
                            ctx.ball.vh = 0.08;
                        }
                        let vch = self.spec.behavior.voice_glyph;
                        self.emit_spark(ctx.particles, viewport, space, vch);
                    } else {
                        desired_heading = rdz.atan2(rdx);
                        has_steer_goal = true;
                        desired_speed = 1.15 * clamp(r_dist / (scale_px * 1.15).max(1.0), 0.36, 1.0);
                        self.behavior = "trot".to_string();
                    }
                }
                BallPhase::Presenting | BallPhase::Admire => {
                    self.ball_timer -= dt;
                    self.behavior = "sit".to_string();
                    want_dip = if self.ball_phase == BallPhase::Presenting && self.ball_timer > 4.25 {
                        0.65
                    } else {
                        0.0
                    };
                    if self.ball_timer <= 0.0 {
                        if self.ball_phase == BallPhase::Presenting {
                            ctx.ball.active = false;
                            ctx.ball.presented = false;
                        }
                        self.ball_phase = BallPhase::Idle;
                        self.pick_next_behavior();
                    }
                }
                BallPhase::Idle => {}
            }
        } else if self.play_mode != PlayMode::None {
            self.wag_boost = self.wag_boost.max(0.8);
            let partner = self
                .play_partner_id
                .and_then(|pid| ctx.peers.iter().find(|p| p.id == pid));
            if self.play_mode == PlayMode::Leave {
                let dxe = (self.exit_x - self.x) * yard_w;
                let dze = ((0.46 - self.z) * yard_h * z_slope) / 0.8;
                desired_heading = dze.atan2(dxe);
                has_steer_goal = true;
                desired_speed = 1.24;
                min_turn_radius = 0.42;
                self.behavior = "trot".to_string();
            } else if self.is_visitor && !self.visitor_entered {
                let entry_x = if self.x < 0.5 { 0.24 } else { 0.76 };
                let entry_z = clamp(partner.map(|p| p.z).unwrap_or(0.52), 0.24, 0.76);
                desired_heading = (((entry_z - self.z) * yard_h * z_slope) / 0.8)
                    .atan2((entry_x - self.x) * yard_w);
                has_steer_goal = true;
                desired_speed = 1.2;
                self.behavior = "trot".to_string();
                if (0.18..=0.82).contains(&self.x) {
                    self.visitor_entered = true;
                }
            } else if let Some(pt) = partner {
                let avg_scale = (scale_px + pt.scale_px) * 0.5;
                let dxp = (pt.x - self.x) * yard_w;
                let dzp = ((pt.z - self.z) * yard_h * z_slope) / 0.8;
                let dist_p = (dxp * dxp + dzp * dzp).sqrt();
                let ang_p = dzp.atan2(dxp);
                target_look_yaw = clamp(angle_diff(ang_p, self.heading) * 0.7, -0.6, 0.6);
                match self.play_mode {
                    PlayMode::Chase => {
                        desired_heading = ang_p;
                        has_steer_goal = true;
                        desired_speed = if dist_p > avg_scale * 1.7 { 1.85 } else { 1.05 };
                        self.behavior = if desired_speed > 1.3 { "zoomies" } else { "trot" }.to_string();
                    }
                    PlayMode::Flee => {
                        desired_heading = ang_p + std::f64::consts::PI;
                        has_steer_goal = true;
                        desired_speed = 1.78;
                        self.behavior = "zoomies".to_string();
                    }
                    PlayMode::Orbit => {
                        let target_r = avg_scale * 1.78;
                        let rad_err = clamp((dist_p - target_r) / (avg_scale * 0.9).max(1.0), -0.9, 0.9);
                        let tan = ang_p + self.play_sign * std::f64::consts::FRAC_PI_2;
                        desired_heading =
                            (tan.sin() + ang_p.sin() * rad_err).atan2(tan.cos() + ang_p.cos() * rad_err);
                        has_steer_goal = true;
                        desired_speed = 1.1;
                        self.behavior = "trot".to_string();
                    }
                    _ => {
                        let max_d = avg_scale * if self.play_mode == PlayMode::Chill { 2.15 } else { 1.88 };
                        if dist_p > max_d {
                            desired_heading = ang_p;
                            has_steer_goal = true;
                            desired_speed = clamp((dist_p - avg_scale * 1.66) / (avg_scale * 1.3).max(1.0), 0.36, 1.15);
                            self.behavior = "trot".to_string();
                        } else {
                            self.behavior = if self.play_mode == PlayMode::Chill {
                                "sit"
                            } else {
                                "stretch"
                            }
                            .to_string();
                        }
                    }
                }
            }
        } else {
            self.behavior_timer -= dt;
            if self.behavior_timer <= 0.0 {
                self.pick_next_behavior();
            }
            if self.perch_phase == PerchPhase::Approach {
                if self.ball_phase != BallPhase::Idle
                    || self.play_mode != PlayMode::None
                    || (self.has_aquatic_mode() && in_water)
                {
                    self.perch_phase = PerchPhase::None;
                    self.active_perch_id = None;
                    self.pending_rest_behavior = None;
                } else {
                    let dx_px = (self.perch_target_x - self.x) * yard_w;
                    let dz_px = ((self.perch_target_z - self.z) * yard_h * z_slope) / 0.8;
                    let dist_px = (dx_px * dx_px + dz_px * dz_px).sqrt();
                    if dist_px < (scale_px * 0.95).max(18.0) {
                        self.perch_phase = PerchPhase::JumpingUp;
                        self.perch_jump_t = 0.0;
                        self.perch_start_x = self.x;
                        self.perch_start_z = self.z;
                        self.perch_start_lift = 0.0;
                        if dist_px > 2.0 {
                            self.heading = dz_px.atan2(dx_px);
                        }
                    } else {
                        desired_heading = dz_px.atan2(dx_px);
                        has_steer_goal = true;
                        desired_speed = self.cruise_speed;
                        self.behavior = "trot".to_string();
                    }
                }
            } else if self.perch_phase == PerchPhase::Perched {
                self.x = self.perch_target_x;
                self.z = self.perch_target_z;
                self.support_lift_norm = self.perch_target_lift;
                desired_speed = 0.0;
                if matches!(self.behavior.as_str(), "trot" | "zoomies" | "hop")
                    || self.ball_phase != BallPhase::Idle
                    || (self.play_mode != PlayMode::None && self.play_mode != PlayMode::Chill)
                {
                    let (z_min, z_max) = self.resolve_terrain_z_bounds(Some(space));
                    self.perch_phase = PerchPhase::JumpingDown;
                    self.perch_jump_t = 0.0;
                    self.perch_start_x = self.x;
                    self.perch_start_z = self.z;
                    self.perch_start_lift = self.support_lift_norm;
                    self.support_lift_norm = 0.0;
                    self.perch_lift_norm = self.perch_start_lift;
                    let dir = if self.heading.cos() >= 0.0 { 1.0 } else { -1.0 };
                    self.perch_target_x = clamp(self.x + dir * 0.08, 0.14, 0.86);
                    self.perch_target_z = clamp(self.z + 0.07, z_min.max(0.12), z_max.min(0.88));
                }
            } else if self.behavior == "trot"
                || self.behavior == "zoomies"
                || (self.behavior == "hop" && self.is_bound_mode())
            {
                let dx_px = (self.target_x - self.x) * yard_w;
                let dz_px = ((self.target_z - self.z) * yard_h * z_slope) / 0.8;
                let dist_px = (dx_px * dx_px + dz_px * dz_px).sqrt();
                if dist_px < scale_px * 0.42 {
                    if (self.behavior == "zoomies"
                        || (self.is_bound_mode() && (self.behavior == "hop" || self.behavior == "trot")))
                        && self.behavior_timer > 0.8
                    {
                        self.pick_wander_target();
                    } else {
                        self.pick_next_behavior();
                        if self.perch_phase == PerchPhase::None
                            && (self.behavior == "trot"
                                || self.behavior == "zoomies"
                                || (self.behavior == "hop" && self.is_bound_mode()))
                        {
                            self.pick_wander_target();
                        }
                    }
                } else {
                    desired_heading = dz_px.atan2(dx_px);
                    has_steer_goal = true;
                    let min_arrive = if self.behavior == "zoomies" {
                        0.85
                    } else if self.is_bound_mode() && (self.behavior == "hop" || self.behavior == "trot") {
                        0.72
                    } else {
                        0.34
                    };
                    let arrive = clamp(dist_px / (scale_px * 1.35).max(1.0), min_arrive, 1.0);
                    let in_aq = self.has_aquatic_mode() && self.swim_blend > 0.35;
                    let mut base_spd = if self.behavior == "zoomies" {
                        if in_aq {
                            self.spec.rig.aquatic.as_ref().map(|a| a.swim_zoomies_speed).unwrap_or(2.35)
                        } else {
                            self.spec.behavior.zoomies_speed
                        }
                    } else {
                        let c_spd = if in_aq {
                            let aq = self.spec.rig.aquatic.as_ref().unwrap();
                            let t = clamp((self.pace_mult - 0.72) / 0.76, 0.0, 1.0);
                            lerp(self.cruise_speed, lerp(aq.swim_speed[0], aq.swim_speed[1], t), self.swim_blend)
                        } else {
                            self.cruise_speed
                        };
                        c_spd * self.pace_mult
                    };
                    if self.spec.locomotion == LocomotionKind::Hover && self.glide_blend > 0.05 {
                        let gb = self.spec.rig.hover.as_ref().map(|h| h.glide_boost).unwrap_or(1.28);
                        base_spd *= lerp(1.0, gb, self.glide_blend);
                    }
                    desired_speed = base_spd * arrive;
                }
            } else if self.behavior == "hop" {
                desired_speed = 0.28;
                if self.jump_offset == 0.0 && self.next_rand() < dt * 1.8 {
                    self.jump_vel = 1.05;
                }
            }
        }

        if self.perch_phase == PerchPhase::Perched && self.ball_phase != BallPhase::Idle {
            let (z_min, z_max) = self.resolve_terrain_z_bounds(Some(space));
            self.perch_phase = PerchPhase::JumpingDown;
            self.perch_jump_t = 0.0;
            self.perch_start_x = self.x;
            self.perch_start_z = self.z;
            self.perch_start_lift = self.support_lift_norm;
            self.support_lift_norm = 0.0;
            self.perch_lift_norm = self.perch_start_lift;
            self.perch_target_x = clamp(self.x + if self.heading.cos() >= 0.0 { 0.08 } else { -0.08 }, 0.14, 0.86);
            self.perch_target_z = clamp(self.z + 0.07, z_min.max(0.12), z_max.min(0.88));
        }

        if desired_speed > 0.05
            && ctx.peers.len() > 1
            && self.play_mode != PlayMode::Leave
            && !matches!(self.perch_phase, PerchPhase::JumpingUp | PerchPhase::JumpingDown)
        {
            let my_b = self.bounds(viewport, space);
            let fhx = desired_heading.cos();
            let fhz = desired_heading.sin();
            let mut avoid_x = 0.0;
            let mut avoid_z = 0.0;
            let mut yield_scale = 1.0_f64;

            for p in ctx.peers {
                if p.id == self.id || p.play_mode == PlayMode::Leave {
                    continue;
                }
                if (my_b.center_y - p.center_y).abs() > (scale_px + p.scale_px) * 0.62 {
                    continue;
                }
                let is_partner = self.play_partner_id == Some(p.id);
                let avg_s = (scale_px + p.scale_px) * 0.5;
                let to_x = (p.x - self.x) * yard_w;
                let to_z = ((p.z - self.z) * yard_h * z_slope) / 0.8;
                let p_spd = p.speed * p.scale_px * 0.42;
                let pred_to_x = to_x + p.heading.cos() * p_spd;
                let pred_to_z = to_z + p.heading.sin() * p_spd;
                let d_now = (to_x * to_x + to_z * to_z).sqrt();
                let d_pred = (pred_to_x * pred_to_x + pred_to_z * pred_to_z).sqrt();
                let use_pred = d_pred < d_now && p_spd > 1.0;
                let vx = if use_pred { pred_to_x } else { to_x };
                let vz = if use_pred { pred_to_z } else { to_z };
                let d = (if use_pred { d_pred } else { d_now }).max(1.0);
                let avoid_radius = avg_s * if is_partner { 0.95 } else { 2.1 };

                if d < avoid_radius {
                    let dot = (vx * fhx + vz * fhz) / d;
                    if d > avg_s * 1.12 && dot < -0.15 {
                        continue;
                    }
                    let cross = fhx * vz - fhz * vx;
                    let side = if cross >= 0.0 { 1.0 } else { -1.0 };
                    let tang_x = (vz / d) * side;
                    let tang_z = (-vx / d) * side;
                    let w = (1.0 - d / avoid_radius).powf(1.15)
                        * if d < avg_s * 1.35 { 2.4 } else { 1.35 };
                    avoid_x += (tang_x * 0.85 - (vx / d) * 0.45) * w;
                    avoid_z += (tang_z * 0.85 - (vz / d) * 0.45) * w;
                    if !is_partner && dot > 0.55 && d < avg_s * 1.45 {
                        yield_scale = yield_scale.min(clamp((d - avg_s * 0.72) / (avg_s * 0.75), 0.25, 1.0));
                    }
                }
            }
            if avoid_x != 0.0 || avoid_z != 0.0 {
                desired_heading = (fhz + avoid_z).atan2(fhx + avoid_x);
                has_steer_goal = true;
                desired_speed *= yield_scale;
            }
        }

        let susp_heading_err = if has_steer_goal {
            angle_diff(desired_heading, self.heading).abs()
        } else {
            0.0
        };
        let (bounding_now, is_bound_style) = if matches!(self.perch_phase, PerchPhase::JumpingUp | PerchPhase::JumpingDown) {
            (false, false)
        } else {
            self.should_use_suspension(desired_speed, susp_heading_err)
        };
        let mut target_body_pitch = 0.0;
        let mut target_bank_roll = 0.0;
        let mut effective_desired_speed = desired_speed;

        if self.spec.locomotion == LocomotionKind::Hover
            && self.active_perch_id.is_some()
            && (self.ball_phase != BallPhase::Idle
                || (self.play_mode != PlayMode::None && self.play_mode != PlayMode::Chill))
        {
            self.active_perch_id = None;
            self.perch_target_lift = 0.0;
        }

        let perch_dist_norm = if self.spec.locomotion == LocomotionKind::Hover && self.active_perch_id.is_some() {
            (self.perch_target_x - self.x).hypot(self.perch_target_z - self.z)
        } else {
            0.0
        };

        let hover_target_support = if self.spec.locomotion == LocomotionKind::Hover && self.active_perch_id.is_some() {
            self.perch_target_lift
        } else {
            0.0
        };
        let hover_wants_flight = if self.spec.locomotion == LocomotionKind::Hover {
            self.spec.rig.hover.as_ref().is_some_and(|h| {
                !h.can_perch
                    || matches!(self.behavior.as_str(), "trot" | "zoomies" | "hop")
                    || self.ball_phase == BallPhase::Chasing
                    || matches!(
                        self.play_mode,
                        PlayMode::Chase | PlayMode::Flee | PlayMode::Orbit | PlayMode::Leave
                    )
            })
        } else {
            false
        };
        let mut force_not_resting = false;

        if self.spec.locomotion == LocomotionKind::Hover {
            let hy0 = self.spec.rig.hover.as_ref().map(|h| h.flight_min).unwrap_or(0.16);
            if hover_wants_flight && self.air_lift_norm < hy0 * 0.72 {
                effective_desired_speed = effective_desired_speed.max(self.cruise_speed * 1.08);
                has_steer_goal = true;
            } else if !hover_wants_flight && self.active_perch_id.is_some() && self.support_lift_norm == 0.0 {
                force_not_resting = true;
                let pdx = (self.perch_target_x - self.x) * yard_w;
                let pdz = ((self.perch_target_z - self.z) * yard_h * z_slope) / 0.8;
                if perch_dist_norm > 0.075 {
                    self.behavior_timer = self.behavior_timer.max(1.5);
                    desired_heading = pdz.atan2(pdx);
                    has_steer_goal = true;
                    effective_desired_speed =
                        self.cruise_speed * if perch_dist_norm > 0.22 { 1.08 } else { 0.72 };
                } else {
                    if perch_dist_norm > 0.008 {
                        desired_heading = pdz.atan2(pdx);
                        has_steer_goal = true;
                    }
                    effective_desired_speed = effective_desired_speed.min(self.cruise_speed * 0.32);
                }
            } else if !hover_wants_flight && self.air_lift_norm > hover_target_support + 0.025 {
                force_not_resting = true;
                let excess = self.air_lift_norm - hover_target_support;
                effective_desired_speed = effective_desired_speed.max(
                    self.cruise_speed * if excess > 0.07 { 0.86 } else { 0.44 },
                );
                if self.cached_water.as_ref().is_some_and(|w| w.mode == WaterMode::Front) && in_water {
                    let land_z = (space.shore_z_at(self.x, self.time) - 0.12).max(0.14);
                    desired_heading = (((land_z - self.z) * yard_h * z_slope) / 0.8).atan2(0.0);
                    has_steer_goal = true;
                }
            }
        }

        if bounding_now {
            let prev_hop_active = self.hop_active;
            self.hop_active = true;
            self.hop_is_bound_style = is_bound_style;
            if !prev_hop_active {
                self.hop_cycle = if is_bound_style { 0.08 } else { 0.14 };
            }
            let c = self.hop_cycle;
            if is_bound_style {
                if (0.16..0.28).contains(&c) {
                    self.speed = self.speed.max(desired_speed * 1.32);
                }
                effective_desired_speed = if (0.16..0.58).contains(&c) {
                    desired_speed * 1.42
                } else {
                    desired_speed * 0.92
                };
            } else if (0.02..0.34).contains(&c) {
                self.speed = self.speed.max(desired_speed * 1.05);
                effective_desired_speed = desired_speed * 1.18;
            } else if (0.34..0.56).contains(&c) {
                effective_desired_speed = desired_speed * 1.12;
            } else {
                effective_desired_speed = desired_speed * 0.96;
            }
            self.jump_vel = 0.0;
        } else {
            self.hop_active = false;
            self.hop_is_bound_style = false;
            self.hop_cycle = 0.0;
        }

        let moved_bl;
        if self.perch_phase == PerchPhase::JumpingUp {
            self.perch_jump_t = (self.perch_jump_t + dt / 0.42).min(1.0);
            let t = self.perch_jump_t;
            let sm = t * t * (3.0 - 2.0 * t);
            let prev_x = self.x;
            let prev_z = self.z;
            self.x = lerp(self.perch_start_x, self.perch_target_x, sm);
            self.z = lerp(self.perch_start_z, self.perch_target_z, sm);
            self.world_x += ((self.x - prev_x) * yard_w) / scale_px.max(1.0);
            self.world_z += ((self.z - prev_z) * yard_h * z_slope) / (scale_px * 0.8).max(1.0);
            self.perch_lift_norm = lerp(0.0, self.perch_target_lift, sm);
            self.jump_offset = (t * std::f64::consts::PI).sin() * 0.24;
            target_body_pitch = (t * std::f64::consts::PI).cos() * 0.28;
            self.speed = 0.85;
            moved_bl = 0.0;
            if t >= 1.0 {
                self.perch_phase = PerchPhase::Perched;
                self.support_lift_norm = self.perch_target_lift;
                self.perch_lift_norm = 0.0;
                self.jump_offset = 0.0;
                self.speed = 0.0;
                self.behavior = self.pending_rest_behavior.take().unwrap_or_else(|| "sit".to_string());
                self.behavior_timer = 5.5 + self.next_rand() * 5.5;
                self.snap_feet_under_body();
            }
        } else if self.perch_phase == PerchPhase::JumpingDown {
            self.perch_jump_t = (self.perch_jump_t + dt / 0.38).min(1.0);
            let t = self.perch_jump_t;
            let sm = t * t * (3.0 - 2.0 * t);
            let prev_x = self.x;
            let prev_z = self.z;
            self.x = lerp(self.perch_start_x, self.perch_target_x, sm);
            self.z = lerp(self.perch_start_z, self.perch_target_z, sm);
            self.world_x += ((self.x - prev_x) * yard_w) / scale_px.max(1.0);
            self.world_z += ((self.z - prev_z) * yard_h * z_slope) / (scale_px * 0.8).max(1.0);
            self.perch_lift_norm = lerp(self.perch_start_lift, 0.0, sm);
            self.jump_offset = (t * std::f64::consts::PI).sin() * 0.18;
            target_body_pitch = -(t * std::f64::consts::PI).sin() * 0.24;
            self.speed = 0.78;
            moved_bl = 0.0;
            if t >= 1.0 {
                self.perch_phase = PerchPhase::None;
                self.active_perch_id = None;
                self.perch_lift_norm = 0.0;
                self.support_lift_norm = 0.0;
                self.jump_offset = 0.0;
                self.snap_feet_under_body();
            }
        } else {
            let (z_bound_min, z_bound_max) = self.resolve_terrain_z_bounds(Some(space));
            let contain = true;
            let skip_horiz = self.is_visitor && (self.play_mode == PlayMode::Leave || !self.visitor_entered);
            if contain && effective_desired_speed > 0.05 {
                let margin_x = clamp((scale_px * 0.58) / yard_w, 0.09, 0.22);
                let z_min = z_bound_min.max(0.13);
                let z_max = z_bound_max.min(0.87);
                let mut sx = desired_heading.cos();
                let mut sz = desired_heading.sin();
                let mut nudged = false;
                if !skip_horiz {
                    if self.x < margin_x {
                        sx += (margin_x - self.x) * 7.0;
                        nudged = true;
                    } else if self.x > 1.0 - margin_x {
                        sx -= (self.x - (1.0 - margin_x)) * 7.0;
                        nudged = true;
                    }
                }
                if self.z < z_min {
                    sz += (z_min - self.z) * 6.5;
                    nudged = true;
                } else if self.z > z_max {
                    sz -= (self.z - z_max) * 6.5;
                    nudged = true;
                }
                if nudged {
                    desired_heading = sz.atan2(sx);
                    has_steer_goal = true;
                }
            }

            let err = if has_steer_goal {
                angle_diff(desired_heading, self.heading)
            } else {
                0.0
            };
            let fetching = !matches!(
                self.ball_phase,
                BallPhase::Idle | BallPhase::Presenting | BallPhase::Admire
            );
            if fetching && err.abs() > 1.0 {
                effective_desired_speed = 0.0;
            }
            let min_arc_spd = if has_steer_goal && err.abs() > 0.35 && effective_desired_speed > 0.05 {
                (effective_desired_speed * 0.72).max(0.42)
            } else {
                effective_desired_speed
            };
            let accel = if min_arc_spd > self.speed { 3.8 } else { 4.8 };
            self.speed = lerp(self.speed, min_arc_spd, 1.0 - (-accel * dt).exp());

            let gallop_thr = self
                .spec
                .rig
                .quadruped
                .as_ref()
                .and_then(|q| q.gait.gallop_threshold);
            let gallop_intended = self.spec.locomotion == LocomotionKind::Quadruped
                && !self.is_bound_mode()
                && (self.behavior == "zoomies" || gallop_thr.is_some_and(|t| desired_speed >= t * 0.9));
            let max_turn = if bounding_now || gallop_intended || fetching {
                (self.speed / min_turn_radius).max(3.6)
            } else {
                self.speed / min_turn_radius
            };
            let target_turn = clamp(err * 2.1, -max_turn, max_turn);
            self.turn_rate = lerp(self.turn_rate, target_turn, 1.0 - (-4.8 * dt).exp());
            self.heading += self.turn_rate * dt;

            let resting_pose = !force_not_resting
                && (matches!(self.behavior.as_str(), "nap" | "sit" | "sniff")
                    || self.ball_phase == BallPhase::Presenting);
            if resting_pose && self.speed < 0.4 && !has_steer_goal {
                let back = -std::f64::consts::FRAC_PI_2;
                let off = angle_diff(self.heading, back);
                let limit = 1.1;
                if off.abs() < limit {
                    let toward = if off >= 0.0 { back + limit } else { back - limit };
                    self.heading += clamp(angle_diff(toward, self.heading), -2.6 * dt, 2.6 * dt);
                }
            }

            let prev_x = self.x;
            let prev_z = self.z;
            let travel_bl = self.speed * dt;
            let dist_px = travel_bl * scale_px;
            self.x += (self.heading.cos() * dist_px) / yard_w;
            self.z += (self.heading.sin() * dist_px * 0.8) / (yard_h * z_slope);
            if !skip_horiz {
                let m_x = clamp((scale_px * 0.34) / yard_w, 0.05, 0.16);
                self.x = clamp(self.x, m_x, 1.0 - m_x);
            }
            self.z = clamp(self.z, z_bound_min, z_bound_max);

            let actual_dx = self.x - prev_x;
            let actual_dz = self.z - prev_z;
            let dx_bl = if actual_dx.abs() < 0.5 {
                (actual_dx * yard_w) / scale_px.max(1.0)
            } else {
                self.heading.cos() * travel_bl
            };
            let dz_bl = (actual_dz * yard_h * z_slope) / (scale_px * 0.8).max(1.0);
            self.world_x += dx_bl;
            self.world_z += dz_bl;
            moved_bl = (dx_bl * dx_bl + dz_bl * dz_bl).sqrt();
        }

        if self.hop_active {
            let (_c_sec, height, pitch_amp, _cr, _ll, _fd, _ce, _fe, stride, _sf) =
                self.resolve_suspension_params(self.hop_is_bound_style);
            let stride_len_bl = if self.hop_is_bound_style { 1.55 } else { 1.7 } * stride;
            let in_air = self.jump_offset > 0.015;
            let phase_step = if moved_bl > 0.001 {
                moved_bl / stride_len_bl
            } else if in_air {
                0.65 * dt
            } else {
                0.0
            };
            self.hop_cycle = (self.hop_cycle + phase_step) % 1.0;
            let t = self.hop_cycle;
            if self.hop_is_bound_style {
                if (0.26..0.62).contains(&t) {
                    let ft = (t - 0.26) / 0.36;
                    let hop_h = height * if self.behavior == "zoomies" { 1.15 } else { 1.0 };
                    self.jump_offset = (ft * std::f64::consts::PI).sin() * hop_h;
                    target_body_pitch = (ft * std::f64::consts::PI).cos() * pitch_amp;
                } else if t < 0.26 {
                    self.jump_offset = 0.0;
                    target_body_pitch = pitch_amp * (0.25 + (t / 0.26) * 0.55);
                } else {
                    self.jump_offset = 0.0;
                    target_body_pitch = -pitch_amp * 0.38 * (1.0 - (t - 0.62) / 0.38);
                }
            } else {
                if (0.30..0.56).contains(&t) {
                    let ext_ft = (t - 0.30) / 0.26;
                    self.jump_offset = (ext_ft * std::f64::consts::PI).sin() * height * 0.85;
                } else if t >= 0.84 {
                    let gath_ft = (t - 0.84) / 0.16;
                    self.jump_offset = (gath_ft * std::f64::consts::PI).sin() * height * 0.36;
                } else {
                    self.jump_offset = 0.0;
                }
                let rock = ((t - 0.46) * std::f64::consts::TAU).sin();
                target_body_pitch = -rock * pitch_amp * 0.95;
            }
        }

        if self.spec.locomotion == LocomotionKind::Swim {
            if let Some(sw) = &self.spec.rig.swim {
                let (dy0, dy1) = self.resolve_swim_depth_range(Some(space), Some(scale_px), Some(viewport.css_h));
                let mut goal_y = if self.behavior == "nap" {
                    clamp(dy1 - 0.05, dy0, dy1)
                } else {
                    clamp(self.target_swim_y, dy0, dy1)
                };
                if ctx.ball.active && self.ball_phase != BallPhase::Idle {
                    let bz = space.z_to_screen_y(ctx.ball.z, viewport.css_h) / viewport.css_h.max(1.0);
                    goal_y = clamp(bz, dy0, dy1);
                }
                let max_vy = sw.vertical_speed * if self.behavior == "zoomies" { 1.5 } else { 1.0 };
                let want_vy = clamp((goal_y - self.swim_y_norm) * 1.7, -max_vy, max_vy);
                self.swim_vy = lerp(self.swim_vy, want_vy, 1.0 - (-3.4 * dt).exp());
                self.swim_y_norm = clamp(self.swim_y_norm + self.swim_vy * dt, dy0, dy1);
                target_body_pitch = clamp(-self.swim_vy * sw.pitch_gain, -0.45, 0.45);
                target_bank_roll = clamp(self.turn_rate * sw.bank_gain, -0.25, 0.25);
            }
        } else if self.has_aquatic_mode() && self.swim_blend > 0.05 {
            if let Some(aq) = &self.spec.rig.aquatic {
                if self.cached_water.as_ref().is_some_and(|w| w.mode == WaterMode::All) {
                    let wz = self.cached_water.as_ref().unwrap();
                    let goal_y = clamp(self.target_swim_y, wz.depth_range[0], wz.depth_range[1]);
                    let want_vy = clamp((goal_y - self.swim_y_norm) * 1.6, -aq.vertical_speed, aq.vertical_speed);
                    self.swim_vy = lerp(self.swim_vy, want_vy, 1.0 - (-3.4 * dt).exp());
                    self.swim_y_norm = clamp(self.swim_y_norm + self.swim_vy * dt, wz.depth_range[0], wz.depth_range[1]);
                    target_body_pitch = lerp(target_body_pitch, clamp(-self.swim_vy * aq.pitch_gain, -0.38, 0.38), self.swim_blend);
                } else {
                    target_body_pitch = lerp(target_body_pitch, (self.time * 2.5).cos() * 0.08, self.swim_blend);
                }
                target_bank_roll = lerp(target_bank_roll, clamp(self.turn_rate * aq.bank_gain, -0.28, 0.28), self.swim_blend);
            }
        } else if self.spec.locomotion == LocomotionKind::Hover {
            if let Some((hy0, hy1, v_spd, glide_thr, p_gain, b_gain, _can_perch)) =
                self.spec.rig.hover.as_ref().map(|h| {
                    (
                        h.flight_min,
                        h.flight_max,
                        h.vertical_speed,
                        h.glide_threshold,
                        h.pitch_gain,
                        h.bank_gain,
                        h.can_perch,
                    )
                })
            {
                let wants_flight = hover_wants_flight;
                if wants_flight && self.support_lift_norm > 0.0 {
                    self.air_lift_norm += self.support_lift_norm;
                    self.support_lift_norm = 0.0;
                    self.active_perch_id = None;
                }
                if !wants_flight && self.support_lift_norm > 0.0 {
                    let pull = 1.0 - (-8.0 * dt).exp();
                    self.x = lerp(self.x, self.perch_target_x, pull);
                    self.z = lerp(self.z, self.perch_target_z, pull);
                    self.air_lift_norm = 0.0;
                    self.air_vy = 0.0;
                    self.speed = 0.0;
                    self.wing_fold_blend = lerp(self.wing_fold_blend, 1.0, 1.0 - (-5.5 * dt).exp());
                    self.glide_blend = 0.0;
                    target_body_pitch = 0.0;
                    target_bank_roll = 0.0;
                } else {
                    if wants_flight && self.target_air_lift < hy0 {
                        self.target_air_lift = hy0 + self.next_rand() * (hy1 - hy0).max(0.04);
                    }
                    let approaching_perch = !wants_flight && self.active_perch_id.is_some() && perch_dist_norm > 0.075;
                    let flare_to_perch = !wants_flight && self.active_perch_id.is_some() && perch_dist_norm <= 0.075;
                    let wait_water = !wants_flight
                        && self.active_perch_id.is_none()
                        && self.cached_water.as_ref().is_some_and(|w| w.mode == WaterMode::Front)
                        && in_water;
                    let mut goal_lift = if wants_flight {
                        clamp(self.target_air_lift, hy0, hy1)
                    } else {
                        hover_target_support
                    };
                    if approaching_perch {
                        goal_lift = hover_target_support + clamp((perch_dist_norm - 0.04) * 0.65, 0.04, 0.26);
                    } else if wait_water {
                        goal_lift = goal_lift.max(0.08);
                    }
                    let base_lift_spd = v_spd * if self.behavior == "zoomies" { 1.45 } else { 1.0 };
                    let max_lift_spd = if wants_flight && self.air_lift_norm < hy0 * 0.72 {
                        base_lift_spd * 1.32
                    } else if !wants_flight {
                        base_lift_spd * 1.15
                    } else {
                        base_lift_spd
                    };
                    let kp = if wants_flight && self.air_lift_norm < hy0 * 0.72 { 2.6 } else { 2.1 };
                    let want_vy = clamp((goal_lift - self.air_lift_norm) * kp, -max_lift_spd, max_lift_spd);
                    self.air_vy = lerp(self.air_vy, want_vy, 1.0 - (-4.2 * dt).exp());
                    self.air_lift_norm = clamp(self.air_lift_norm + self.air_vy * dt, hover_target_support, hy1 + 0.18);
                    if flare_to_perch {
                        self.speed *= (-5.0 * dt).exp();
                        let pull = 1.0 - (-6.5 * dt).exp();
                        let prev_x = self.x;
                        let prev_z = self.z;
                        self.x = lerp(self.x, self.perch_target_x, pull);
                        self.z = lerp(self.z, self.perch_target_z, pull);
                        self.world_x += ((self.x - prev_x) * yard_w) / scale_px.max(1.0);
                        self.world_z += ((self.z - prev_z) * yard_h * z_slope) / (scale_px * 0.8).max(1.0);
                    }
                    let excess = self.air_lift_norm - hover_target_support;
                    let can_touchdown = !wants_flight && !approaching_perch && !wait_water;
                    if can_touchdown
                        && excess < 0.025
                        && (self.active_perch_id.is_none() || perch_dist_norm < 0.04)
                    {
                        self.speed *= (-6.0 * dt).exp();
                        if hover_target_support > 0.0
                            && excess < 0.018
                            && perch_dist_norm < 0.025
                            && self.wing_fold_blend > 0.65
                        {
                            self.support_lift_norm = hover_target_support;
                            self.air_lift_norm = 0.0;
                        }
                    }
                    let want_fold = if can_touchdown
                        && excess < 0.055
                        && (self.active_perch_id.is_none() || perch_dist_norm < 0.06)
                    {
                        1.0
                    } else {
                        0.0
                    };
                    self.wing_fold_blend = lerp(self.wing_fold_blend, want_fold, 1.0 - (-5.5 * dt).exp());
                    let is_gliding = wants_flight && (self.air_vy < -glide_thr || (self.glide_blend > 0.5 && self.air_vy < 0.01));
                    self.glide_blend = lerp(
                        self.glide_blend,
                        if is_gliding { 1.0 } else { 0.0 },
                        1.0 - (-3.8 * dt).exp(),
                    );
                    if !wants_flight && excess > 0.01 {
                        let flare = clamp(1.0 - excess / 0.09, 0.0, 1.0) * clamp(self.speed / 0.35, 0.0, 1.0);
                        target_body_pitch = clamp(self.air_vy * p_gain + flare * 0.24, -0.28, 0.32);
                    } else if wants_flight && self.air_lift_norm < hy0 * 0.72 {
                        target_body_pitch = clamp(self.air_vy * p_gain + 0.14, -0.22, 0.32);
                    } else if wants_flight {
                        target_body_pitch = clamp(self.air_vy * p_gain - self.glide_blend * 0.06, -0.28, 0.28);
                    } else {
                        target_body_pitch = 0.0;
                    }
                    target_bank_roll = if wants_flight && excess > 0.05 {
                        clamp(self.turn_rate * b_gain, -0.34, 0.34)
                    } else {
                        0.0
                    };
                }
            }
        }

        let pitch_rate = if self.hop_active { 14.0 } else { 7.5 };
        self.body_pitch = lerp(self.body_pitch, target_body_pitch, 1.0 - (-pitch_rate * dt).exp());
        self.bank_roll = lerp(self.bank_roll, target_bank_roll, 1.0 - (-6.0 * dt).exp());

        let curvature = if self.speed > 0.1 {
            self.turn_rate / self.speed.max(0.45)
        } else {
            0.0
        };
        self.spine_bend = lerp(
            self.spine_bend,
            clamp(curvature * 0.22, -0.32, 0.32),
            1.0 - (-5.2 * dt).exp(),
        );

        let resting = self.sit_blend > 0.5
            || self.nap_blend > 0.5
            || self.stretch_blend > 0.5
            || self.stalk_blend > 0.5;
        if self.hop_active || matches!(self.perch_phase, PerchPhase::JumpingUp | PerchPhase::JumpingDown) {
            self.snap_feet_under_body();
        } else if let (Some(feet), Some(gp)) = (&mut self.feet, &self.gait_params) {
            update_feet_with_params(
                feet,
                &mut self.gait_phase,
                dt,
                moved_bl,
                resting,
                self.heading,
                self.turn_rate,
                self.speed,
                self.world_x,
                self.world_z,
                self.paw_y,
                gp,
            );
        } else if self.speed > 0.05 {
            let stride = self.spec.rig.biped.as_ref().map(|b| b.step_stride).unwrap_or(0.34).max(0.15);
            self.gait_phase = (self.gait_phase + moved_bl / stride) % 1.0;
        }

        self.particle_timer -= dt;
        if self.particle_timer <= 0.0 {
            let base_y = self.compute_base_screen_y(scale_px, viewport.css_h, space);
            let lift_px = self.compute_screen_lift_px(base_y, viewport.css_h);
            if self.behavior == "nap" && self.nap_blend > 0.75 {
                self.particle_timer = 1.5 + self.next_rand() * 0.85;
                let col_x = self.x * viewport.cols as f64 + self.heading.cos() * 4.0;
                let ground_row = (base_y - lift_px) / viewport.cell_h.max(1.0);
                ctx.particles.push(Particle {
                    col_x,
                    row_y: ground_row - (scale_px * 0.54) / viewport.cell_h.max(1.0),
                    ch: self.spec.behavior.sleep_glyph,
                    age: 0.0,
                    max_age: 1.9,
                    is_accent: false,
                });
            } else if (self.spec.locomotion == LocomotionKind::Swim || (self.has_aquatic_mode() && self.swim_blend > 0.55)) && self.speed > 0.15 {
                self.particle_timer = 0.7 + self.next_rand() * 0.9;
                let col_x = self.x * viewport.cols as f64 + self.heading.cos() * 3.0;
                let base_row = base_y / viewport.cell_h.max(1.0);
                ctx.particles.push(Particle {
                    col_x,
                    row_y: base_row - (scale_px * 0.36) / viewport.cell_h.max(1.0),
                    ch: if self.next_rand() < 0.5 { 'o' } else { '.' },
                    age: 0.0,
                    max_age: 1.5,
                    is_accent: false,
                });
            } else {
                self.particle_timer = 0.5;
            }
        }

        let br = 1.0 - (-4.7 * dt).exp();
        let is_stretch = self.behavior == "stretch" || self.behavior == "kyohi";
        self.sit_blend = lerp(self.sit_blend, if self.behavior == "sit" { 1.0 } else { 0.0 }, br);
        self.nap_blend = lerp(self.nap_blend, if self.behavior == "nap" { 1.0 } else { 0.0 }, br);
        self.sniff_blend = lerp(self.sniff_blend, if self.behavior == "sniff" { 1.0 } else { 0.0 }, br);
        self.stretch_blend = lerp(self.stretch_blend, if is_stretch { 1.0 } else { 0.0 }, br);
        self.stalk_blend = lerp(self.stalk_blend, want_stalk, 1.0 - (-8.5 * dt).exp());
        self.dip_blend = lerp(self.dip_blend, want_dip, 1.0 - (-9.0 * dt).exp());
        self.run_blend = lerp(
            self.run_blend,
            clamp((self.speed - 1.2) / 0.58, 0.0, 1.0),
            1.0 - (-5.0 * dt).exp(),
        );
        self.look_pitch = lerp(self.look_pitch, target_look_pitch, 1.0 - (-6.0 * dt).exp());
        self.look_yaw = lerp(self.look_yaw, target_look_yaw, 1.0 - (-6.0 * dt).exp());

        let two_pi_cap = std::f64::consts::PI * 2048.0;
        let clamped_spd = self.speed.min(2.5);
        let mut undulate_rate =
            (2.1 + self.speed.min(2.4) * 1.1) * (1.0 - self.nap_blend * 0.88);
        if self.spec.locomotion == LocomotionKind::Swim {
            if let Some(sw) = &self.spec.rig.swim {
                undulate_rate = sw.undulate_freq * (0.65 + clamped_spd * 0.65);
            }
        } else if let (Some(aq_s), true) = (&self.spec.rig.aquatic, self.swim_blend > 0.01) {
            let aq_rate = aq_s.undulate_freq * (0.6 + clamped_spd * 0.55);
            undulate_rate = lerp(undulate_rate, aq_rate, self.swim_blend);
        }
        self.undulate_phase_acc = (self.undulate_phase_acc + undulate_rate * dt) % two_pi_cap;
        let wag_intensity = clamp(if self.pet_timer > 0.0 { 1.0 } else { self.wag_boost }, 0.0, 1.0);
        let wag_rate = lerp(3.0, 8.8, wag_intensity) * (1.0 - self.nap_blend * 0.85);
        self.tail_wag_phase = (self.tail_wag_phase + wag_rate * dt) % two_pi_cap;
        let sway_rate = lerp(2.0, 5.8, self.stalk_blend) * (1.0 - self.nap_blend * 0.85);
        self.tail_sway_phase = (self.tail_sway_phase + sway_rate * dt) % two_pi_cap;

        let want_tongue = if matches!(self.ball_phase, BallPhase::Returning | BallPhase::Pickup) {
            0.0
        } else if self.run_blend > 0.45
            || self.pet_timer > 0.0
            || matches!(self.play_mode, PlayMode::Chase | PlayMode::Flee)
        {
            1.0
        } else {
            0.0
        };
        self.smooth_tongue = lerp(self.smooth_tongue, want_tongue, 1.0 - (-5.5 * dt).exp());
    }

    fn render(&self, grid: &mut Grid, ctx: &ActorRenderContext<'_>) {
        let pose = self.compute_pose();
        let heading = pose.heading;
        let eff_size = self.effective_size();
        let scale_px = ctx.space.actor_scale_px(ctx.viewport.css_w, ctx.viewport.css_h, self.z, eff_size);
        let base_y = self.compute_base_screen_y(scale_px, ctx.viewport.css_h, ctx.space);
        let screen_lift_px = self.compute_screen_lift_px(base_y, ctx.viewport.css_h);
        let is_aqua = self.spec.locomotion == LocomotionKind::Swim
            || (self.has_aquatic_mode() && self.swim_blend > 0.45);
        let ground_y_override = if is_aqua {
            Some(base_y)
        } else {
            None
        };
        let min_row_clip = if self.spec.locomotion == LocomotionKind::Swim {
            ctx.space.water_zone().and_then(|wz| {
                if wz.mode == WaterMode::Front {
                    let horizon_row = ((ctx.space.horizon_y() * ctx.viewport.rows as f64).round() as usize).max(2);
                    let worst_z = (wz.shore_z + wz.shore_wave_amp * 1.35).min(0.88);
                    let shore_row = (ctx.space.z_to_screen_y(worst_z, ctx.viewport.rows as f64).round() as usize)
                        .clamp(horizon_row + 3, ctx.viewport.rows.saturating_sub(5));
                    Some(shore_row as i64 + 1)
                } else {
                    None
                }
            })
        } else {
            None
        };
        let opts = SdfRenderOpts {
            jump_offset: if is_aqua { 0.0 } else { self.jump_offset },
            altitude_y: pose.altitude_y,
            screen_lift_px,
            ground_y_override,
            shadow_enabled: self.spec.bounds.shadow_enabled && !is_aqua,
            rx_min: self.spec.bounds.rx_min,
            rx_span: self.spec.bounds.rx_span,
            ry_min: self.spec.bounds.ry_min,
            ry_span: self.spec.bounds.ry_span,
            min_row_clip,
        };
        let vol = DataAnimalSdfVolume::prepare(
            Arc::clone(&self.spec),
            pose,
            &self.variant,
            self.collar,
        );
        render_sdf_actor(
            grid,
            &vol,
            self.x,
            self.z,
            eff_size,
            heading,
            ctx.lane_depth_offset,
            ctx.viewport,
            ctx.space,
            ctx.lighting,
            &opts,
        );
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
