use crate::core::math::{clamp, lerp, smoothstep, v3, V3};

#[derive(Clone, Copy)]
pub struct Foot {
    pub sock_x: f64,
    pub sock_z: f64,
    pub wx: f64,
    pub wz: f64,
    pub wy: f64,
    pub start_x: f64,
    pub start_z: f64,
    pub target_x: f64,
    pub target_z: f64,
    pub step: f64,
    pub dur: f64,
    pub lift: f64,
}

#[derive(Clone, Copy)]
pub struct FrontLeg {
    pub root: V3,
    pub elbow: V3,
    pub paw: V3,
}

#[derive(Clone, Copy)]
pub struct HindLeg {
    pub root: V3,
    pub stifle: V3,
    pub hock: V3,
    pub paw: V3,
}

#[derive(Clone, Debug)]
pub struct QuadGaitParams {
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
}

impl Default for QuadGaitParams {
    fn default() -> Self {
        QuadGaitParams {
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
        }
    }
}

pub fn create_feet(sockets: [(f64, f64); 4], heading: f64, paw_y: f64) -> [Foot; 4] {
    let ch = heading.cos();
    let sh = heading.sin();
    let mk = |sx: f64, sz: f64| Foot {
        sock_x: sx,
        sock_z: sz,
        wx: sx * ch - sz * sh,
        wz: sx * sh + sz * ch,
        wy: paw_y,
        start_x: sx * ch - sz * sh,
        start_z: sx * sh + sz * ch,
        target_x: sx * ch - sz * sh,
        target_z: sx * sh + sz * ch,
        step: 1.0,
        dur: 0.26,
        lift: 0.06,
    };
    [
        mk(sockets[0].0, sockets[0].1),
        mk(sockets[1].0, sockets[1].1),
        mk(sockets[2].0, sockets[2].1),
        mk(sockets[3].0, sockets[3].1),
    ]
}

pub fn solve2(root: V3, target: V3, l1: f64, l2: f64, min_mid_y: f64, min_paw_y: f64) -> (V3, V3, V3) {
    let dx = target.x - root.x;
    let dy = target.y - root.y;
    let raw_dist = (dx * dx + dy * dy).sqrt();
    let max_reach = ((l1 + l2) * 0.99).max(0.001);
    let min_reach = (l1 - l2).abs() + 0.015;
    let dist = clamp(raw_dist, min_reach, max_reach);
    let base_angle = dy.atan2(dx);
    let cos_a = clamp((l1 * l1 + dist * dist - l2 * l2) / (2.0 * l1 * dist), -1.0, 1.0);
    let joint_angle = base_angle - cos_a.acos();
    let mid = v3(
        root.x + joint_angle.cos() * l1,
        (root.y + joint_angle.sin() * l1).max(min_mid_y),
        lerp(root.z, target.z, 0.5),
    );
    let scale = if raw_dist > max_reach && raw_dist > 1e-4 {
        max_reach / raw_dist
    } else {
        1.0
    };
    let paw = v3(
        root.x + dx * scale,
        (root.y + dy * scale).max(min_paw_y),
        target.z,
    );
    (root, mid, paw)
}

pub fn solve_canine_hind_leg(
    hip: V3,
    paw_target: V3,
    sit: f64,
    nap: f64,
    paw_y: f64,
    femur_stand: f64,
    femur_fold: f64,
    tibia: f64,
    metatarsal: f64,
) -> HindLeg {
    let fold = sit.max(nap);
    let paw_rel_x = paw_target.x - hip.x;
    let lift = (paw_target.y - paw_y).max(0.0);
    let femur_len = lerp(femur_stand, femur_fold, fold);
    let femur_angle = lerp(-1.24, -0.58, fold)
        + clamp(paw_rel_x * 1.45 + lift * 1.5, -0.44, 0.56) * (1.0 - fold * 0.75);
    let stifle = v3(
        hip.x + femur_angle.cos() * femur_len,
        (hip.y + femur_angle.sin() * femur_len).max(0.1),
        hip.z * 1.03,
    );
    let lower = solve2(stifle, paw_target, tibia, metatarsal, 0.055, 0.032);
    HindLeg {
        root: hip,
        stifle,
        hock: lower.1,
        paw: lower.2,
    }
}

#[allow(clippy::too_many_arguments)]
fn launch_step(
    feet: &mut [Foot; 4],
    idx: usize,
    settle: bool,
    cycle_dist: f64,
    swing_duty: f64,
    foot_travel: f64,
    heading: f64,
    turn_rate: f64,
    speed: f64,
    world_x: f64,
    world_z: f64,
    gp: &QuadGaitParams,
) {
    let dur = if settle {
        0.2
    } else {
        clamp((cycle_dist * swing_duty) / speed.max(0.34), 0.16, 0.32)
    };
    let lift = if settle {
        0.036
    } else {
        lerp(gp.min_lift, gp.max_lift, clamp(speed / gp.lift_max_speed, 0.0, 1.0))
    };
    let reach = if settle {
        0.0
    } else {
        (foot_travel * 0.52 + if idx < 2 { gp.front_reach_bonus } else { 0.0 })
            .min(gp.max_reach_ahead)
    };
    let pred_h = heading + turn_rate * dur;
    let mid_h = heading + turn_rate * dur * 0.5;
    let travel = if settle { 0.0 } else { speed * dur };
    let pred_x = world_x + mid_h.cos() * travel;
    let pred_z = world_z + mid_h.sin() * travel;
    let f = &mut feet[idx];
    f.start_x = f.wx;
    f.start_z = f.wz;
    let sx = f.sock_x + reach;
    f.target_x = pred_x + sx * pred_h.cos() - f.sock_z * pred_h.sin();
    f.target_z = pred_z + sx * pred_h.sin() + f.sock_z * pred_h.cos();
    f.step = 0.0;
    f.dur = dur;
    f.lift = lift;
}

#[allow(clippy::too_many_arguments)]
pub fn update_feet_with_params(
    feet: &mut [Foot; 4],
    gait_phase: &mut f64,
    dt: f64,
    moved_bl: f64,
    resting: bool,
    heading: f64,
    turn_rate: f64,
    speed: f64,
    world_x: f64,
    world_z: f64,
    paw_y: f64,
    gp: &QuadGaitParams,
) {
    let ch = heading.cos();
    let sh = heading.sin();

    for f in feet.iter_mut() {
        if f.step < 1.0 {
            f.step = (f.step + dt / f.dur).min(1.0);
            let t = smoothstep(f.step);
            f.wx = lerp(f.start_x, f.target_x, t);
            f.wz = lerp(f.start_z, f.target_z, t);
            let arc = (f.step.powf(0.78) * std::f64::consts::PI).sin();
            f.wy = paw_y + arc * f.lift;
            if f.step >= 1.0 {
                f.wx = f.target_x;
                f.wz = f.target_z;
                f.wy = paw_y;
            }
        }
    }

    if resting {
        let k = 1.0 - (-5.0 * dt).exp();
        for f in feet.iter_mut() {
            let ix = world_x + f.sock_x * ch - f.sock_z * sh;
            let iz = world_z + f.sock_x * sh + f.sock_z * ch;
            f.wx = lerp(f.wx, ix, k);
            f.wz = lerp(f.wz, iz, k);
            f.wy = paw_y;
            f.step = 1.0;
        }
        return;
    }

    let moving = speed > 0.08 || turn_rate.abs() > 0.14;
    let trot_mix = clamp((speed - gp.trot_threshold) / gp.trot_blend_width, 0.0, 1.0);
    let swing_duty = lerp(gp.walk_swing_duty, gp.trot_swing_duty, trot_mix);
    let foot_travel = clamp(
        0.28 + speed * gp.foot_travel_speed_gain,
        gp.min_foot_travel,
        gp.max_foot_travel,
    );
    let cycle_dist = foot_travel / (1.0 - swing_duty);

    let prev_phase = *gait_phase;
    let advance = (moved_bl + turn_rate.abs() * 0.1 * dt) / cycle_dist;
    *gait_phase = (*gait_phase + advance) % 1.0;

    let cur_phase = *gait_phase;
    let crossed = |target: f64| -> bool {
        if advance <= 1e-5 {
            return false;
        }
        let t = target.rem_euclid(1.0);
        if prev_phase <= cur_phase {
            t > prev_phase && t <= cur_phase
        } else {
            t > prev_phase || t <= cur_phase
        }
    };
    let triggers = [
        (0.75 + 0.25 * trot_mix) % 1.0,
        0.25 + 0.25 * trot_mix,
        0.5,
        0.0,
    ];
    let opposite = [1usize, 0, 3, 2];
    let flags = [
        crossed(triggers[0]),
        crossed(triggers[1]),
        crossed(triggers[2]),
        crossed(triggers[3]),
    ];

    if moving {
        for i in 0..4 {
            if feet[i].step < 1.0 {
                continue;
            }
            let opp = opposite[i];
            if feet[opp].step < 0.62 && speed < 1.55 {
                continue;
            }
            let ideal_x = world_x + feet[i].sock_x * ch - feet[i].sock_z * sh;
            let ideal_z = world_z + feet[i].sock_x * sh + feet[i].sock_z * ch;
            let err = ((feet[i].wx - ideal_x).powi(2) + (feet[i].wz - ideal_z).powi(2)).sqrt();
            let gate = if speed < 0.1 {
                foot_travel * 0.45
            } else {
                foot_travel * 0.85
            };
            if flags[i] || err > gate {
                launch_step(
                    feet, i, false, cycle_dist, swing_duty, foot_travel, heading, turn_rate,
                    speed, world_x, world_z, gp,
                );
            }
        }
    } else {
        let airborne = feet.iter().any(|f| f.step < 1.0);
        if !airborne {
            let mut worst_idx = -1i32;
            let mut worst_err = 0.065;
            for i in 0..4 {
                let ideal_x = world_x + feet[i].sock_x * ch - feet[i].sock_z * sh;
                let ideal_z = world_z + feet[i].sock_x * sh + feet[i].sock_z * ch;
                let err =
                    ((feet[i].wx - ideal_x).powi(2) + (feet[i].wz - ideal_z).powi(2)).sqrt();
                if err > worst_err {
                    worst_err = err;
                    worst_idx = i as i32;
                }
            }
            if worst_idx != -1 {
                launch_step(
                    feet,
                    worst_idx as usize,
                    true,
                    cycle_dist,
                    swing_duty,
                    foot_travel,
                    heading,
                    turn_rate,
                    speed,
                    world_x,
                    world_z,
                    gp,
                );
            }
        }
    }

    for f in feet.iter_mut() {
        let ideal_x = world_x + f.sock_x * ch - f.sock_z * sh;
        let ideal_z = world_z + f.sock_x * sh + f.sock_z * ch;
        let dx = f.wx - ideal_x;
        let dz = f.wz - ideal_z;
        let d = (dx * dx + dz * dz).sqrt();
        if d > gp.tether_radius {
            f.wx = ideal_x + (dx / d) * gp.tether_radius;
            f.wz = ideal_z + (dz / d) * gp.tether_radius;
        }
    }
}
