use crate::core::grid::Grid;
use crate::core::matcher::{glyph_for, match_edge, SAMPLE_CIRCLES};
use crate::core::math::{clamp, v3, Rgb, V3};
use crate::core::scene::{SceneLighting, SceneSpace, Viewport};

pub const CAM_COS: f64 = 0.95233;
pub const CAM_SIN: f64 = 0.30506;

pub fn smin(a: f64, b: f64, k: f64) -> f64 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

pub fn sd_round_cone(p: V3, a: V3, b: V3, ra: f64, rb: f64) -> f64 {
    let bax = b.x - a.x;
    let bay = b.y - a.y;
    let baz = b.z - a.z;
    let pax = p.x - a.x;
    let pay = p.y - a.y;
    let paz = p.z - a.z;
    let l2 = bax * bax + bay * bay + baz * baz;
    let mut h = if l2 > 1e-6 {
        (pax * bax + pay * bay + paz * baz) / l2
    } else {
        0.0
    };
    h = clamp(h, 0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    let dz = paz - baz * h;
    (dx * dx + dy * dy + dz * dz).sqrt() - (ra + (rb - ra) * h)
}

pub fn sd_sphere(p: V3, c: V3, r: f64) -> f64 {
    ((p.x - c.x).powi(2) + (p.y - c.y).powi(2) + (p.z - c.z).powi(2)).sqrt() - r
}

pub fn sd_ellipsoid(p: V3, c: V3, rx: f64, ry: f64, rz: f64) -> f64 {
    let dx = (p.x - c.x) / rx;
    let dy = (p.y - c.y) / ry;
    let dz = (p.z - c.z) / rz;
    let k0 = (dx * dx + dy * dy + dz * dz).sqrt();
    if k0 < 1e-6 {
        return -rx.min(ry).min(rz);
    }
    let wx = dx / rx;
    let wy = dy / ry;
    let wz = dz / rz;
    let k1 = (wx * wx + wy * wy + wz * wz).sqrt();
    (k0 * (k0 - 1.0)) / k1
}

pub struct Hit {
    pub hit: bool,
    pub l: V3,
    pub n: V3,
    pub mat: u8,
    pub depth: f64,
    pub min_dist: f64,
}

pub fn new_hit() -> Hit {
    Hit {
        hit: false,
        l: v3(0.0, 0.0, 0.0),
        n: v3(0.0, 0.0, 1.0),
        mat: 0,
        depth: 999.0,
        min_dist: 999.0,
    }
}

pub trait SdfVolume {
    fn yaw_trig(&self) -> (f64, f64);
    fn bound(&self) -> (f64, f64, f64);
    fn eval_sdf(&self, p: V3) -> f64;
    fn classify(&self, p: V3) -> u8;
    fn shade(&self, hit: &Hit, lighting: &SceneLighting) -> (f64, Rgb);
}

pub struct SculptLight {
    pub fresnel: f64,
    #[allow(dead_code)]
    pub rim: f64,
    pub lit: f64,
}

pub fn compute_sculpt_lighting(hit: &Hit, lighting: &SceneLighting) -> SculptLight {
    let dir = lighting.light_dir;
    let ndl = hit.n.x * dir[0] + hit.n.y * dir[1] + hit.n.z * dir[2];
    let diff = clamp(ndl * 0.56 + 0.44, 0.0, 1.0);
    let fresnel = (1.0 - hit.n.z.max(0.0)).powf(2.1);
    let rim = fresnel * (hit.n.y * 0.45 + 0.55);
    let ao = 0.74 + 0.26 * (hit.l.y / 0.55).min(1.0);
    let lit = (diff * ao * 0.92 + rim * (0.28 + lighting.rim_strength * 0.35)).min(1.0);
    SculptLight { fresnel, rim, lit }
}

pub fn finalize_shaded_color(
    base: Rgb,
    tonal: f64,
    sculpt: &SculptLight,
    is_primary: bool,
    lighting: &SceneLighting,
) -> (f64, Rgb) {
    let raw = if lighting.is_dark {
        0.26 + sculpt.lit * 0.68 + tonal
    } else {
        0.94 - sculpt.lit * 0.42 + sculpt.fresnel * 0.14 + tonal
    };
    let weight = clamp(raw, 0.2, 0.96);
    let gain = if is_primary { 1.0 } else { 0.84 + sculpt.lit * 0.24 };
    let rim_mix = (sculpt.rim * lighting.rim_strength).min(0.55);
    let r = (base.0 as f64 * gain).min(255.0);
    let g = (base.1 as f64 * gain).min(255.0);
    let b = (base.2 as f64 * gain).min(255.0);
    (
        weight,
        (
            (r + (lighting.rim_color.0 as f64 - r) * rim_mix).min(255.0) as u8,
            (g + (lighting.rim_color.1 as f64 - g) * rim_mix).min(255.0) as u8,
            (b + (lighting.rim_color.2 as f64 - b) * rim_mix).min(255.0) as u8,
        ),
    )
}

pub fn trace_sdf_ray(vol: &dyn SdfVolume, wx: f64, wy: f64, shading: bool) -> Hit {
    let mut out = new_hit();
    let (bound_x, bound_y, bound_r) = vol.bound();
    let bdx = wx - bound_x;
    let bdy = wy - bound_y;
    let r2 = bound_r * bound_r;
    let d2 = bdx * bdx + bdy * bdy;
    if d2 > r2 {
        out.min_dist = d2.sqrt() - bound_r + 0.2;
        return out;
    }
    let z_half = (r2 - d2).sqrt();
    let (cy, sy) = vol.yaw_trig();
    let mut wz = z_half + 0.04;
    let wz_min = -z_half - 0.04;
    let mut min_dist = 1e6;

    for _ in 0..16 {
        let ry = wy * CAM_COS + wz * CAM_SIN;
        let rz = -wy * CAM_SIN + wz * CAM_COS;
        let lx = wx * cy + rz * sy;
        let lz = -wx * sy + rz * cy;
        let p = v3(lx, ry, lz);
        let dist = vol.eval_sdf(p);
        if dist < min_dist {
            min_dist = dist;
        }
        if dist < 0.007 {
            out.hit = true;
            out.l = p;
            out.depth = 1.2 - wz;
            out.min_dist = 0.0;
            if !shading {
                return out;
            }
            let e = 0.0065;
            let d1 = vol.eval_sdf(v3(lx + e, ry - e, lz - e));
            let d2s = vol.eval_sdf(v3(lx - e, ry - e, lz + e));
            let d3 = vol.eval_sdf(v3(lx - e, ry + e, lz - e));
            let d4 = vol.eval_sdf(v3(lx + e, ry + e, lz + e));
            let nlx = d1 - d2s - d3 + d4;
            let nly = -d1 - d2s + d3 + d4;
            let nlz = -d1 + d2s - d3 + d4;
            let inv = 1.0 / (nlx * nlx + nly * nly + nlz * nlz).sqrt().max(1e-6);
            let ulx = nlx * inv;
            let uly = nly * inv;
            let ulz = nlz * inv;
            let wnx = ulx * cy - ulz * sy;
            let wny = uly;
            let wnz = ulx * sy + ulz * cy;
            out.n = v3(wnx, wny * CAM_COS - wnz * CAM_SIN, wny * CAM_SIN + wnz * CAM_COS);
            out.mat = vol.classify(p);
            return out;
        }
        wz -= dist.max(0.014);
        if wz < wz_min {
            break;
        }
    }
    out.hit = false;
    out.depth = 999.0;
    out.min_dist = min_dist;
    out
}

#[derive(Clone, Copy, Debug)]
pub struct SdfRenderOpts {
    pub jump_offset: f64,
    pub altitude_y: f64,
    pub screen_lift_px: f64,
    pub ground_y_override: Option<f64>,
    pub shadow_enabled: bool,
    pub rx_min: f64,
    pub rx_span: f64,
    pub ry_min: f64,
    pub ry_span: f64,
    pub min_row_clip: Option<i64>,
}

impl Default for SdfRenderOpts {
    fn default() -> Self {
        SdfRenderOpts {
            jump_offset: 0.0,
            altitude_y: 0.0,
            screen_lift_px: 0.0,
            ground_y_override: None,
            shadow_enabled: true,
            rx_min: 0.24,
            rx_span: 0.24,
            ry_min: 0.09,
            ry_span: 0.08,
            min_row_clip: None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_sdf_actor(
    grid: &mut Grid,
    vol: &dyn SdfVolume,
    x: f64,
    z: f64,
    size: f64,
    heading: f64,
    lane_depth_offset: f64,
    viewport: &Viewport,
    space: &dyn SceneSpace,
    lighting: &SceneLighting,
    opts: &SdfRenderOpts,
) {
    let cw = viewport.cell_w;
    let chh = viewport.cell_h;
    let off_x = viewport.offset_x;
    let off_y = viewport.offset_y;
    let css_w = viewport.css_w;
    let css_h = viewport.css_h;
    let scale = space.actor_scale_px(css_w, css_h, z, size);
    let world_x = x * css_w;
    let ground_y = opts.ground_y_override.unwrap_or_else(|| space.z_to_screen_y(z, css_h));
    let body_base_y = ground_y - (opts.jump_offset + opts.altitude_y) * scale * 0.4 - opts.screen_lift_px;
    let inv = 1.0 / scale.max(1.0);

    if opts.shadow_enabled {
        let elev = opts.jump_offset + opts.altitude_y + opts.screen_lift_px / (scale * 0.45).max(1.0);
        let air_shrink = (1.0 - elev * 0.38).max(0.22);
        let shadow_fade = (1.0 - elev * 0.28).max(0.25);
        let ch = heading.cos().abs();
        let rx = scale * (opts.rx_min + opts.rx_span * ch) * air_shrink;
        let ry = scale * (opts.ry_min + opts.ry_span * (1.0 - ch)) * air_shrink;
        let min_c = ((world_x - rx - off_x) / cw).floor() as i64;
        let max_c = ((world_x + rx - off_x) / cw).ceil() as i64;
        let min_r = ((ground_y - ry - off_y) / chh).floor() as i64;
        let max_r = ((ground_y + ry - off_y) / chh).ceil() as i64;
        for row in min_r..=max_r {
            let py = off_y + (row as f64 + 0.5) * chh;
            let ny = (py - ground_y) / ry.max(1.0);
            for col in min_c..=max_c {
                let px = off_x + (col as f64 + 0.5) * cw;
                let nx = (px - world_x) / rx.max(1.0);
                let d2 = nx * nx + ny * ny;
                if d2 < 1.0 {
                    let dens = (1.0 - d2) * if lighting.is_dark { 0.24 } else { 0.26 } * shadow_fade;
                    let sym = if dens > 0.15 {
                        ':'
                    } else if dens > 0.07 {
                        '.'
                    } else {
                        ' '
                    };
                    if sym != ' ' {
                        grid.write(col, row, sym, lighting.shadow, 80.0);
                    }
                }
            }
        }
    }

    let pad_x = scale * 0.96 / cw;
    let pad_top = scale * 1.18 / chh;
    let pad_bot = scale * 0.28 / chh;
    let min_col = (((world_x - off_x) / cw - pad_x).floor() as i64).max(0);
    let max_col = (((world_x - off_x) / cw + pad_x).ceil() as i64).min(viewport.cols as i64 - 1);
    let min_row = (((body_base_y - off_y) / chh - pad_top).floor() as i64).max(0);
    let max_row =
        (((body_base_y - off_y) / chh + pad_bot).ceil() as i64).min(viewport.rows as i64 - 1);

    let cell_local_w = cw * inv;
    let cell_local_h = chh * inv;
    let miss_cutoff = cell_local_h * 0.62;

    for row in min_row..=max_row {
        if let Some(clip_r) = opts.min_row_clip {
            if row < clip_r {
                continue;
            }
        }
        let wy = (body_base_y - off_y - (row as f64 + 0.5) * chh) * inv;
        for col in min_col..=max_col {
            let wx = (off_x + (col as f64 + 0.5) * cw - world_x) * inv;
            let center = trace_sdf_ray(vol, wx, wy, true);
            if !center.hit && center.min_dist > miss_cutoff {
                continue;
            }
            if center.hit && center.n.z >= 0.36 {
                let (weight, rgb) = vol.shade(&center, lighting);
                let ch = glyph_for(weight, col as usize, row as usize);
                if ch != ' ' {
                    grid.write(col, row, ch, rgb, lane_depth_offset + center.depth);
                }
                continue;
            }

            let mut sample = if center.hit { Some(center) } else { None };
            let mut v = [0.0f64; 6];
            for k in 0..6 {
                let sx = wx + (SAMPLE_CIRCLES[k].0 - 0.5) * cell_local_w;
                let sy = wy - (SAMPLE_CIRCLES[k].1 - 0.5) * cell_local_h;
                let h = trace_sdf_ray(vol, sx, sy, sample.is_none());
                if h.hit {
                    v[k] = 1.0;
                    if sample.is_none() {
                        sample = Some(h);
                    }
                }
            }
            let Some(hit) = sample else { continue };
            let (weight, rgb) = vol.shade(&hit, lighting);
            let w = weight.max(0.46);
            let mut vw = [0.0f64; 6];
            for k in 0..6 {
                vw[k] = v[k] * w;
            }
            let ch = if v.iter().all(|&x| x > 0.5) {
                glyph_for(weight, col as usize, row as usize)
            } else {
                match_edge(vw, 1.9)
            };
            if ch != ' ' {
                grid.write(col, row, ch, rgb, lane_depth_offset + hit.depth);
            }
        }
    }
}
