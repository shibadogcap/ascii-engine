use std::any::Any;
use std::sync::Arc;

use crate::core::character::{
    ActorBounds, ActorRenderContext, ActorUpdateContext, CastItem, CharacterActor, PlayMode,
    SocialDirective, WorldEvent,
};
use crate::core::grid::Grid;
use crate::core::math::{angle_diff, clamp, lerp, mulberry32, v3, V3};
use crate::core::quadruped::{
    create_feet, solve2, solve_canine_hind_leg, update_feet_with_params, Foot, FrontLeg,
    QuadGaitParams,
};
use crate::core::scene::{Particle, SceneSpace, Viewport};
use crate::core::sdf::{render_sdf_actor, SdfRenderOpts};
use crate::data::sdf_runtime::{BipedLegPose, DataAnimalPose, DataAnimalSdfVolume, WingPose};
use crate::data::spec::{AnimalSpecV1, BallReaction, LocomotionKind, QuadGaitMode};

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
    last_scale_px: f64,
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
        let target_x = clamp(item.x + item.heading.cos() * 0.28, 0.16, 0.84);
        let target_z = clamp(item.z + item.heading.sin() * 0.24, 0.18, 0.84);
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
            time: rng() * 10.0,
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
            last_scale_px: 0.0,
            rng_seed: rng_state.max(1),
        };
        actor.snap_still();
        actor
    }

    fn resolve_suspension_params(&self, is_bound_style: bool) -> (f64, f64, f64, f64, f64, f64, f64, f64) {
        let g = self.spec.rig.quadruped.as_ref().map(|q| &q.gait);
        let cycle_sec = g
            .and_then(|x| x.bound_cycle_sec)
            .unwrap_or(if is_bound_style { 0.62 } else { 0.46 });
        let height = g
            .and_then(|x| x.bound_height)
            .unwrap_or(if is_bound_style { 0.6 } else { 0.24 });
        let pitch_amp = g
            .and_then(|x| x.bound_pitch_amp)
            .unwrap_or(if is_bound_style { 0.32 } else { 0.18 });
        let crouch = g
            .and_then(|x| x.bound_crouch)
            .unwrap_or(if is_bound_style { 0.05 } else { 0.024 });
        let lead_lag = clamp(
            g.and_then(|x| x.bound_lead_lag)
                .unwrap_or(if is_bound_style { 0.0 } else { 0.14 }),
            0.0,
            0.35,
        );
        let flight_duty = clamp(
            g.and_then(|x| x.bound_flight_duty)
                .unwrap_or(if is_bound_style { 0.62 } else { 0.54 }),
            0.25,
            0.85,
        );
        let crouch_end = (1.0 - flight_duty) * 0.58;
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
        mode == QuadGaitMode::Bound || self.behavior == "hop"
    }

    fn should_use_suspension(&self, desired_speed: f64) -> (bool, bool) {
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
        if mode == QuadGaitMode::Bound || self.behavior == "hop" {
            return (true, true);
        }
        if mode == QuadGaitMode::Gallop {
            return (true, false);
        }
        if let Some(t) = thr {
            if desired_speed >= t
                || (self.hop_active && desired_speed.max(self.speed) >= t * 0.85)
            {
                return (true, false);
            }
        }
        (false, false)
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
            let bob = (self.time * bf).sin() * ba * scale_px * 0.25;
            return self.swim_y_norm * css_h + bob;
        }
        space.z_to_screen_y(self.z, css_h)
    }

    fn compute_screen_lift_px(&self, ground_y: f64, css_h: f64) -> f64 {
        if self.spec.locomotion != LocomotionKind::Hover {
            return 0.0;
        }
        (self.air_lift_norm * css_h).min((ground_y - css_h * 0.16).max(0.0))
    }

    fn next_rand(&mut self) -> f64 {
        let mut r = mulberry32(self.rng_seed);
        self.rng_seed = self.rng_seed.wrapping_add(0x6d2b_79f5).max(1);
        r()
    }

    fn pick_wander_target(&mut self) {
        if self.spec.locomotion == LocomotionKind::Swim {
            let (dy0, dy1) = self
                .spec
                .rig
                .swim
                .as_ref()
                .map(|s| (s.depth_min, s.depth_max))
                .unwrap_or((0.22, 0.82));
            for attempt in 0..6 {
                let cand = dy0 + self.next_rand() * (dy1 - dy0).max(0.05);
                if (cand - self.swim_y_norm).abs() >= 0.16 || attempt == 5 {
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

        if self.next_rand() < 0.48 {
            let z_band = if self.z > 0.5 {
                0.12 + self.next_rand() * 0.28
            } else {
                0.6 + self.next_rand() * 0.28
            };
            self.target_x = 0.14 + self.next_rand() * 0.72;
            self.target_z = z_band;
            return;
        }

        let base_h = self.heading;
        for _ in 0..8 {
            let spread = (self.next_rand() - 0.5) * std::f64::consts::PI * 1.25;
            let dist = 0.26 + self.next_rand() * 0.38;
            let tx = self.x + (base_h + spread).cos() * dist;
            let tz = self.z + (base_h + spread).sin() * dist;
            if (0.12..=0.88).contains(&tx) && (0.1..=0.9).contains(&tz) {
                self.target_x = tx;
                self.target_z = tz;
                return;
            }
        }
        self.target_x = 0.16 + self.next_rand() * 0.68;
        self.target_z = 0.14 + self.next_rand() * 0.72;
    }

    pub(crate) fn set_behavior_timed(&mut self, behavior: &str, dur: f64) {
        let next = normalize_behavior(&self.spec, Some(behavior));
        self.ball_phase = BallPhase::Idle;
        self.behavior = next.clone();
        self.behavior_timer = dur;
        if next == "trot" || next == "zoomies" || (next == "hop" && self.is_bound_mode()) {
            self.pick_wander_target();
            if next == "trot" || next == "hop" {
                let (c_min, c_max) = (self.spec.behavior.cruise_min, self.spec.behavior.cruise_max);
                self.cruise_speed = c_min + self.next_rand() * (c_max - c_min).max(0.05);
            }
        } else if next == "hop" {
            self.pick_wander_target();
            self.jump_vel = 1.18;
            self.wag_boost = 0.85;
        }
    }

    fn pick_next_behavior(&mut self) {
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
                        self.set_behavior_timed(&beh, d);
                        return;
                    }
                }
            }
        }
        let r = self.next_rand();
        if self.day_phase == "night" {
            let beh = if r < 0.72 { "nap" } else if r < 0.88 { "sit" } else { "trot" };
            let d = 8.0 + self.next_rand() * 6.0;
            self.set_behavior_timed(beh, d);
        } else if r < 0.5 {
            let d = 5.5 + self.next_rand() * 5.5;
            self.set_behavior_timed("trot", d);
        } else if r < 0.72 {
            let d = 4.0 + self.next_rand() * 4.0;
            self.set_behavior_timed("sit", d);
        } else if r < 0.86 {
            let d = 3.0 + self.next_rand() * 2.5;
            self.set_behavior_timed("sniff", d);
        } else {
            let d = 3.0 + self.next_rand() * 1.2;
            self.set_behavior_timed("stretch", d);
        }
    }

    fn emit_spark(
        &mut self,
        particles: &mut Vec<Particle>,
        viewport: &Viewport,
        space: &dyn SceneSpace,
        ch: char,
    ) {
        let scale_px = space.actor_scale_px(viewport.css_w, viewport.css_h, self.z, self.size);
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

        let (_cycle_sec, _height, _pitch_amp, susp_crouch, susp_lead_lag, susp_flight_duty, susp_crouch_end, susp_flight_end) =
            self.resolve_suspension_params(self.hop_is_bound_style);
        let crouch_drop = if self.hop_active && self.hop_cycle < susp_crouch_end {
            ((self.hop_cycle / susp_crouch_end.max(0.02)) * std::f64::consts::FRAC_PI_2).sin()
        } else {
            0.0
        };
        let mut hip_x = sp.hip[0];
        let mut hip_y = sp.hip[1] + bounce_hind - self.run_blend * 0.025 - crouch_drop * susp_crouch;
        let mut chest_x = sp.chest[0];
        let mut chest_y =
            sp.chest[1] + bounce_front - self.run_blend * 0.025 - crouch_drop * susp_crouch * 0.7;
        let mut head_x = sp.head[0] + self.run_blend * 0.03;
        let mut head_y = sp.head[1] + bounce_front * 0.85 - self.run_blend * 0.03 + breath * sp.breath_amp
            - crouch_drop * susp_crouch * 0.5;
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
        let undulate_freq = swim_spec.as_ref().map(|s| s.undulate_freq).unwrap_or(4.2);
        let undulate_phase = self.time * undulate_freq * (0.65 + self.speed * 0.65);
        if self.spec.locomotion == LocomotionKind::Swim {
            if let Some(sw) = swim_spec {
                let amp = sw.undulate_amp * (0.45 + self.speed.min(1.2) * 0.6);
                hip_z += (undulate_phase - 0.9).sin() * amp;
                waist_z += (undulate_phase - 0.3).sin() * amp * 0.7;
                chest_z += (undulate_phase + 0.3).sin() * amp * 0.4;
                head_z += (undulate_phase + 0.8).sin() * amp * 0.25;
            }
        }

        let hip = v3(hip_x, hip_y, hip_z);
        let chest = v3(chest_x, chest_y, chest_z);
        let head = v3(head_x, head_y, head_z);
        let waist = v3(
            (hip_x + chest_x) * 0.5,
            (hip_y + chest_y) * 0.5 + sp.waist_arch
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
        let wag_freq = if self.pet_timer > 0.0 || self.wag_boost > 0.45 { 9.5 } else { 3.2 };
        let wag_amp = (1.0 - self.nap_blend * 0.9)
            * (0.05 + self.wag_boost * 0.24 + if self.pet_timer > 0.0 { 0.2 } else { 0.0 });
        let tail_wag = (self.time * wag_freq).sin() * wag_amp - bend * 0.32;
        let tail_spec = &self.spec.tail;
        let tail_pitch = tail_spec.base_pitch
            + self.sniff_blend * 0.12
            + self.stretch_blend * 0.14
            - self.nap_blend * 0.5;
        let tail_curl = lerp(1.0 + self.wag_boost * 0.04, tail_spec.nap_curl, self.nap_blend);
        let tail_lift = clamp(
            tail_spec.base_lift
                + self.wag_boost * 0.28
                - self.sit_blend * 0.72
                - self.stalk_blend * 0.55
                - self.nap_blend * 0.8,
            0.1,
            1.15,
        );
        let tail_sway = (self.time * if self.stalk_blend > 0.5 { 6.5 } else { 2.1 }).sin()
            * (1.0 - self.nap_blend * 0.85)
            * 0.065;

        let (mut front_right, mut front_left, mut hind_right, mut hind_left) = (None, None, None, None);
        if let (Some(feet), Some(q)) = (&self.feet, &self.spec.rig.quadruped) {
            let ch = self.heading.cos();
            let sh = self.heading.sin();
            let foot_local = |idx: usize, is_front: bool, z_sign: f64| -> V3 {
                let f = feet[idx];
                if self.hop_active {
                    let t_leg = (self.hop_cycle + if z_sign < 0.0 { susp_lead_lag } else { 0.0 }) % 1.0;
                    let c_end = susp_crouch_end.max(0.02);
                    let f_end = susp_flight_end;
                    let mid_flight = c_end + susp_flight_duty * 0.52;
                    let lx;
                    let mut ly = self.paw_y;
                    if t_leg < c_end {
                        let p = t_leg / c_end;
                        lx = f.sock_x + lerp(0.02, if is_front { -0.04 } else { 0.09 }, p);
                    } else if t_leg < mid_flight {
                        let p = (t_leg - c_end) / (mid_flight - c_end).max(0.02);
                        lx = f.sock_x
                            + lerp(
                                if is_front { -0.02 } else { 0.06 },
                                if is_front { 0.15 } else { -0.18 },
                                p,
                            );
                        ly = self.paw_y + lerp(0.01, if is_front { 0.1 } else { 0.055 }, p);
                    } else if t_leg < f_end {
                        let p = (t_leg - mid_flight) / (f_end - mid_flight).max(0.02);
                        lx = f.sock_x
                            + lerp(
                                if is_front { 0.15 } else { -0.18 },
                                if is_front { 0.17 } else { 0.07 },
                                p,
                            );
                        ly = self.paw_y
                            + lerp(
                                if is_front { 0.1 } else { 0.055 },
                                if is_front { 0.015 } else { 0.06 },
                                p,
                            );
                    } else {
                        let p = (t_leg - f_end) / (1.0 - f_end).max(0.02);
                        lx = f.sock_x + lerp(if is_front { 0.16 } else { 0.06 }, 0.02, p);
                        ly = self.paw_y + lerp(0.01, 0.0, p);
                    }
                    return v3(lx + z_sign * 0.008, ly, f.sock_z);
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
                let moving_mix = clamp(self.speed / 0.35, 0.0, 1.0) * (1.0 - self.sit_blend.max(self.nap_blend));
                let ang = self.gait_phase * std::f64::consts::TAU;
                let p_r = ang.sin();
                let p_l = -p_r;
                let stride = bp.step_stride * 0.5 * moving_mix;
                let lift_r = ang.cos().max(0.0) * bp.step_lift * moving_mix;
                let lift_l = (-ang.cos()).max(0.0) * bp.step_lift * moving_mix;
                roll_angle = ang.sin() * bp.waddle_roll * moving_mix;
                biped_right = Some(BipedLegPose {
                    hip: v3(hip_x + bp.hip_offset[0], hip_y + bp.hip_offset[1], hip_z + bp.stance_z),
                    paw: v3(hip_x + bp.hip_offset[0] + p_r * stride, self.paw_y + lift_r, bp.stance_z),
                });
                biped_left = Some(BipedLegPose {
                    hip: v3(hip_x + bp.hip_offset[0], hip_y + bp.hip_offset[1], hip_z - bp.stance_z),
                    paw: v3(hip_x + bp.hip_offset[0] + p_l * stride, self.paw_y + lift_l, -bp.stance_z),
                });
                if let Some(w) = &bp.wing {
                    let excited = self.pet_timer > 0.0
                        || self.ball_phase != BallPhase::Idle
                        || self.stretch_blend > 0.4
                        || self.jump_offset > 0.02;
                    let amp = w.flap_amp
                        * if excited { 1.45 } else { 0.25 + moving_mix * 0.45 }
                        * (1.0 - self.nap_blend * 0.9);
                    let flap = (self.time * w.flap_freq).sin() * amp;
                    wing_right = Some(WingPose {
                        root: v3(chest_x + w.root_offset[0], chest_y + w.root_offset[1], chest_z + w.root_offset[2]),
                        tip: v3(chest_x + w.tip_offset[0], chest_y + w.tip_offset[1] + flap, chest_z + w.tip_offset[2] + flap.abs() * 0.35),
                        ra: w.ra,
                        rb: w.rb,
                    });
                    wing_left = Some(WingPose {
                        root: v3(chest_x + w.root_offset[0], chest_y + w.root_offset[1], chest_z - w.root_offset[2]),
                        tip: v3(chest_x + w.tip_offset[0], chest_y + w.tip_offset[1] + flap, chest_z - w.tip_offset[2] - flap.abs() * 0.35),
                        ra: w.ra,
                        rb: w.rb,
                    });
                }
            }
        }

        if self.spec.locomotion == LocomotionKind::Hover {
            if let Some(hov) = &self.spec.rig.hover {
                if let Some(w) = &hov.wing {
                    let gate = (1.0 - self.wing_fold_blend) * (1.0 - self.glide_blend * 0.78);
                    let flap = (self.time * hov.wing_flap_freq).sin() * hov.wing_flap_amp * gate;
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
        self.size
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
            let (_c_sec, h, pitch_amp, _cr, _ll, f_duty, c_end, _f_end) =
                self.resolve_suspension_params(self.hop_is_bound_style);
            self.hop_active = true;
            self.hop_cycle = c_end + f_duty * 0.3;
            self.jump_offset = h * 0.86;
            self.body_pitch = pitch_amp * 0.5;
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
            let (dy0, dy1) = self
                .spec
                .rig
                .swim
                .as_ref()
                .map(|s| (s.depth_min, s.depth_max))
                .unwrap_or((0.22, 0.82));
            if self.behavior == "nap" {
                self.swim_y_norm = (dy1 - 0.04).min(0.72);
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
        let scale_px = space.actor_scale_px(viewport.css_w, viewport.css_h, self.z, self.size);
        let base_y = self.compute_base_screen_y(scale_px, viewport.css_h, space);
        let lift_px = self.compute_screen_lift_px(base_y, viewport.css_h);
        let jump_px = if self.spec.locomotion == LocomotionKind::Swim {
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
        let yard_w = viewport.css_w.max(1.0);
        let yard_h = (viewport.css_h * (space.floor_bottom_y() - space.horizon_y()).max(0.05)).max(1.0);
        let s = space.actor_scale_px(viewport.css_w, viewport.css_h, self.z, self.size);
        let z_slope = space.z_slope(self.z);
        let m_x = clamp((s * 0.34) / yard_w, 0.05, 0.16);
        let prev_x = self.x;
        let prev_z = self.z;
        self.x = clamp(self.x + dx_norm, m_x, 1.0 - m_x);
        self.z = clamp(self.z + dz_norm, 0.08, 0.92);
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
        let s = space.actor_scale_px(viewport.css_w, viewport.css_h, self.z, self.size);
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

        let scale_px = space.actor_scale_px(viewport.css_w, viewport.css_h, self.z, self.size);
        self.last_scale_px = scale_px;
        let yard_w = viewport.css_w.max(1.0);
        let yard_h = (viewport.css_h * (space.floor_bottom_y() - space.horizon_y()).max(0.05)).max(1.0);
        let z_slope = space.z_slope(self.z);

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
            if self.behavior == "trot"
                || self.behavior == "zoomies"
                || (self.behavior == "hop" && self.is_bound_mode())
            {
                let dx_px = (self.target_x - self.x) * yard_w;
                let dz_px = ((self.target_z - self.z) * yard_h * z_slope) / 0.8;
                let dist_px = (dx_px * dx_px + dz_px * dz_px).sqrt();
                if dist_px < scale_px * 0.42 {
                    self.pick_next_behavior();
                    if self.behavior == "trot"
                        || self.behavior == "zoomies"
                        || (self.behavior == "hop" && self.is_bound_mode())
                    {
                        self.pick_wander_target();
                    }
                } else {
                    desired_heading = dz_px.atan2(dx_px);
                    has_steer_goal = true;
                    let arrive = clamp(dist_px / (scale_px * 1.35).max(1.0), 0.34, 1.0);
                    let base_spd = if self.behavior == "zoomies" {
                        self.spec.behavior.zoomies_speed
                    } else {
                        self.cruise_speed
                    };
                    desired_speed = base_spd * arrive;
                }
            } else if self.behavior == "hop" {
                desired_speed = 0.28;
                if self.jump_offset == 0.0 && self.next_rand() < dt * 1.8 {
                    self.jump_vel = 1.05;
                }
            }
        }

        if desired_speed > 0.05 && ctx.peers.len() > 1 && self.play_mode != PlayMode::Leave {
            let mut rx = 0.0;
            let mut rz = 0.0;
            for p in ctx.peers {
                if p.id == self.id || p.play_mode == PlayMode::Leave {
                    continue;
                }
                let avg_s = (scale_px + p.scale_px) * 0.5;
                let dx = (self.x - p.x) * yard_w;
                let dz = ((self.z - p.z) * yard_h * z_slope) / 0.8;
                let d = (dx * dx + dz * dz).sqrt();
                let min_sep = avg_s * 1.44;
                if d > 1.0 && d < min_sep {
                    let push = (1.0 - d / min_sep) * 2.1;
                    rx += (dx / d) * push;
                    rz += (dz / d) * push;
                }
            }
            if rx != 0.0 || rz != 0.0 {
                desired_heading = (desired_heading.sin() + rz).atan2(desired_heading.cos() + rx);
                has_steer_goal = true;
            }
        }

        let (bounding_now, is_bound_style) = self.should_use_suspension(desired_speed);
        let mut target_body_pitch = 0.0;
        let mut target_bank_roll = 0.0;
        let mut effective_desired_speed = desired_speed;

        if bounding_now {
            let (cycle_sec, height, pitch_amp, _crouch, _lead_lag, flight_duty, crouch_end, flight_end) =
                self.resolve_suspension_params(is_bound_style);
            self.hop_active = true;
            self.hop_is_bound_style = is_bound_style;
            let prev_cycle = self.hop_cycle;
            let fast = self.behavior == "zoomies" || self.play_mode == PlayMode::Flee;
            let cycle_dur = if fast {
                cycle_sec * if is_bound_style { 0.74 } else { 0.88 }
            } else {
                cycle_sec
            };
            self.hop_cycle = (self.hop_cycle + dt / cycle_dur.max(0.15)) % 1.0;
            if self.hop_cycle < crouch_end {
                effective_desired_speed = desired_speed * if is_bound_style { 0.14 } else { 0.82 };
                self.jump_offset = 0.0;
                target_body_pitch = -pitch_amp * 0.22;
            } else if self.hop_cycle < flight_end {
                let ft = (self.hop_cycle - crouch_end) / flight_duty.max(0.05);
                let hop_h = height
                    * if self.behavior == "zoomies" {
                        if is_bound_style { 1.25 } else { 1.12 }
                    } else {
                        1.0
                    };
                self.jump_offset = (ft * std::f64::consts::PI).sin() * hop_h;
                effective_desired_speed = desired_speed
                    * if is_bound_style {
                        1.82 - 0.4 * ft
                    } else {
                        1.16 - 0.14 * ft
                    };
                target_body_pitch = (ft * std::f64::consts::PI).cos() * pitch_amp;
            } else {
                self.jump_offset = 0.0;
                effective_desired_speed = desired_speed * if is_bound_style { 0.16 } else { 0.86 };
                target_body_pitch = -pitch_amp * 0.26;
                if prev_cycle < flight_end {
                    let ch = self.heading.cos();
                    let sh = self.heading.sin();
                    let wx0 = self.world_x;
                    let wz0 = self.world_z;
                    let py0 = self.paw_y;
                    if let Some(feet) = &mut self.feet {
                        for f in feet.iter_mut() {
                            f.wx = wx0 + f.sock_x * ch - f.sock_z * sh;
                            f.wz = wz0 + f.sock_x * sh + f.sock_z * ch;
                            f.wy = py0;
                            f.step = 1.0;
                        }
                    }
                }
            }
            self.jump_vel = 0.0;
        } else {
            self.hop_active = false;
            self.hop_is_bound_style = false;
            self.hop_cycle = 0.0;
        }

        let contain = true;
        let skip_horiz = self.is_visitor && (self.play_mode == PlayMode::Leave || !self.visitor_entered);
        if contain && effective_desired_speed > 0.05 {
            let margin_x = clamp((scale_px * 0.58) / yard_w, 0.09, 0.22);
            let margin_z = 0.13;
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
            if self.z < margin_z {
                sz += (margin_z - self.z) * 5.5;
                nudged = true;
            } else if self.z > 1.0 - margin_z {
                sz -= (self.z - (1.0 - margin_z)) * 5.5;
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
        let accel = if min_arc_spd > self.speed { 3.0 } else { 4.4 };
        self.speed = lerp(self.speed, min_arc_spd, 1.0 - (-accel * dt).exp());

        let max_turn = if bounding_now || fetching {
            (self.speed / min_turn_radius).max(3.2)
        } else {
            self.speed / min_turn_radius
        };
        let target_turn = clamp(err * 2.1, -max_turn, max_turn);
        self.turn_rate = lerp(self.turn_rate, target_turn, 1.0 - (-4.8 * dt).exp());
        self.heading += self.turn_rate * dt;

        let resting_pose = matches!(self.behavior.as_str(), "nap" | "sit" | "sniff")
            || self.ball_phase == BallPhase::Presenting;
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
        self.z = clamp(self.z, 0.06, 0.94);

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
        let moved_bl = (dx_bl * dx_bl + dz_bl * dz_bl).sqrt();

        if self.spec.locomotion == LocomotionKind::Swim {
            if let Some(sw) = &self.spec.rig.swim {
                let (dy0, dy1) = (sw.depth_min, sw.depth_max);
                let mut goal_y = if self.behavior == "nap" {
                    (dy1 - 0.04).min(0.72)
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
        } else if self.spec.locomotion == LocomotionKind::Hover {
            if let Some((hy0, hy1, v_spd, glide_thr, p_gain, b_gain, can_perch)) =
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
                let wants_flight = !can_perch
                    || matches!(self.behavior.as_str(), "trot" | "zoomies" | "hop")
                    || self.ball_phase == BallPhase::Chasing
                    || matches!(
                        self.play_mode,
                        PlayMode::Chase | PlayMode::Flee | PlayMode::Orbit | PlayMode::Leave
                    );
                if wants_flight && self.target_air_lift < hy0 {
                    self.target_air_lift = hy0 + self.next_rand() * (hy1 - hy0).max(0.04);
                }
                let goal_lift = if wants_flight {
                    clamp(self.target_air_lift, hy0, hy1)
                } else {
                    0.0
                };
                let max_lift_spd = v_spd * if self.behavior == "zoomies" { 1.45 } else { 1.0 };
                let want_vy = clamp((goal_lift - self.air_lift_norm) * 2.0, -max_lift_spd, max_lift_spd);
                self.air_vy = lerp(self.air_vy, want_vy, 1.0 - (-4.0 * dt).exp());
                self.air_lift_norm = clamp(self.air_lift_norm + self.air_vy * dt, 0.0, hy1 + 0.08);
                if !wants_flight && self.air_lift_norm < 0.03 {
                    self.speed *= (-6.0 * dt).exp();
                }
                let want_fold = if !wants_flight && self.air_lift_norm < 0.06 {
                    1.0
                } else {
                    0.0
                };
                self.wing_fold_blend = lerp(self.wing_fold_blend, want_fold, 1.0 - (-5.5 * dt).exp());
                let is_gliding = wants_flight && self.air_vy < -glide_thr;
                self.glide_blend = lerp(
                    self.glide_blend,
                    if is_gliding { 1.0 } else { 0.0 },
                    1.0 - (-3.8 * dt).exp(),
                );
                target_body_pitch = if wants_flight {
                    clamp(self.air_vy * p_gain - self.glide_blend * 0.06, -0.28, 0.28)
                } else {
                    0.0
                };
                target_bank_roll = if wants_flight && self.air_lift_norm > 0.05 {
                    clamp(self.turn_rate * b_gain, -0.34, 0.34)
                } else {
                    0.0
                };
            }
        }

        self.body_pitch = lerp(self.body_pitch, target_body_pitch, 1.0 - (-7.5 * dt).exp());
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
        if self.hop_active {
            let ch = self.heading.cos();
            let sh = self.heading.sin();
            let wx0 = self.world_x;
            let wz0 = self.world_z;
            let py0 = self.paw_y;
            if let Some(feet) = &mut self.feet {
                for f in feet.iter_mut() {
                    f.wx = wx0 + f.sock_x * ch - f.sock_z * sh;
                    f.wz = wz0 + f.sock_x * sh + f.sock_z * ch;
                    f.wy = py0;
                    f.step = 1.0;
                }
            }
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
            } else if self.spec.locomotion == LocomotionKind::Swim && self.speed > 0.15 {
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
        let scale_px = ctx.space.actor_scale_px(ctx.viewport.css_w, ctx.viewport.css_h, self.z, self.size);
        let base_y = self.compute_base_screen_y(scale_px, ctx.viewport.css_h, ctx.space);
        let screen_lift_px = self.compute_screen_lift_px(base_y, ctx.viewport.css_h);
        let ground_y_override = if self.spec.locomotion == LocomotionKind::Swim {
            Some(base_y)
        } else {
            None
        };
        let opts = SdfRenderOpts {
            jump_offset: if self.spec.locomotion == LocomotionKind::Swim { 0.0 } else { self.jump_offset },
            altitude_y: pose.altitude_y,
            screen_lift_px,
            ground_y_override,
            shadow_enabled: self.spec.bounds.shadow_enabled,
            rx_min: self.spec.bounds.rx_min,
            rx_span: self.spec.bounds.rx_span,
            ry_min: self.spec.bounds.ry_min,
            ry_span: self.spec.bounds.ry_span,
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
            self.size,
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
