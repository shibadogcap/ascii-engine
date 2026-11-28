use crate::core::grid::Grid;
use crate::core::math::{clamp, Rgb};

pub const CELL_W: f64 = 8.0;
pub const CELL_H: f64 = 16.0;

pub const YARD_TOP: f64 = 0.45;
pub const YARD_BOT: f64 = 0.89;
pub const PERSP: f64 = 1.38;

#[derive(Clone, Debug)]
pub struct Viewport {
    pub cols: usize,
    pub rows: usize,
    pub cell_w: f64,
    pub cell_h: f64,
    pub offset_x: f64,
    pub offset_y: f64,
    pub css_w: f64,
    pub css_h: f64,
}

impl Viewport {
    pub fn from_grid_and_env(cols: usize, rows: usize) -> Self {
        let cell_w = std::env::var("ASCII_ENGINE_CELLW")
            .or_else(|_| std::env::var("ASCII_SHIBA_CELLW"))
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(CELL_W);
        let cell_h = std::env::var("ASCII_ENGINE_CELLH")
            .or_else(|_| std::env::var("ASCII_SHIBA_CELLH"))
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(CELL_H);
        let offset_x: f64 = std::env::var("ASCII_ENGINE_OFFX")
            .or_else(|_| std::env::var("ASCII_SHIBA_OFFX"))
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        let offset_y: f64 = std::env::var("ASCII_ENGINE_OFFY")
            .or_else(|_| std::env::var("ASCII_SHIBA_OFFY"))
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        let css_w: f64 = std::env::var("ASCII_ENGINE_CSSW")
            .or_else(|_| std::env::var("ASCII_SHIBA_CSSW"))
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(cols as f64 * cell_w);
        let css_h: f64 = std::env::var("ASCII_ENGINE_CSSH")
            .or_else(|_| std::env::var("ASCII_SHIBA_CSSH"))
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(rows as f64 * cell_h);
        Viewport {
            cols,
            rows,
            cell_w,
            cell_h,
            offset_x,
            offset_y,
            css_w,
            css_h,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SceneLighting {
    pub theme_id: String,
    pub is_dark: bool,
    pub bg: Rgb,
    pub light_dir: [f64; 3],
    pub rim_color: Rgb,
    pub rim_strength: f64,
    pub mono_ink: Rgb,
    pub mono_mid: Rgb,
    pub mono_muted: Rgb,
    pub mono_accent: Rgb,
    pub shadow: Rgb,
    pub ball: Rgb,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WaterMode {
    All,
    Front,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PerchKind {
    Bird,
    Jump,
    Any,
}

#[derive(Clone, Debug)]
pub struct WaterZone {
    pub mode: WaterMode,
    pub surface_y: f64,
    pub shore_z: f64,
    pub shore_wave_amp: f64,
    pub shore_wave_freq: f64,
    pub depth_range: [f64; 2],
}

#[derive(Clone, Debug)]
pub struct StagePerch {
    pub id: String,
    pub x: f64,
    pub z: f64,
    pub y: f64,
    pub width: f64,
    pub kinds: Vec<PerchKind>,
}

pub fn depth_for_z(z: f64) -> f64 {
    65.0 - clamp(z, 0.0, 1.0) * 55.0
}

pub trait SceneSpace {
    #[allow(dead_code)]
    fn kind(&self) -> &str;
    fn horizon_y(&self) -> f64;
    fn floor_bottom_y(&self) -> f64;
    #[allow(dead_code)]
    fn perspective_pow(&self) -> f64;
    fn z_to_screen_y(&self, z: f64, css_h: f64) -> f64;
    fn screen_y_to_z(&self, screen_y: f64, css_h: f64) -> f64;
    fn z_slope(&self, z: f64) -> f64;
    fn actor_scale_px(&self, css_w: f64, css_h: f64, z: f64, size: f64) -> f64;
    fn water_zone(&self) -> Option<&WaterZone> {
        None
    }
    fn perches(&self) -> &[StagePerch] {
        &[]
    }
    fn shore_z_at(&self, norm_x: f64, time: f64) -> f64 {
        let Some(wz) = self.water_zone() else {
            return 1.2;
        };
        if wz.mode == WaterMode::All {
            return 0.0;
        }
        let freq = wz.shore_wave_freq.max(0.1);
        let w1 = (norm_x * std::f64::consts::PI * 1.45 * freq + 0.4 + time * 0.45).sin() * wz.shore_wave_amp;
        let w2 = (norm_x * std::f64::consts::PI * 3.1 * freq - 0.6).cos() * wz.shore_wave_amp * 0.35;
        clamp(wz.shore_z + w1 + w2, 0.12, 0.88)
    }
    fn is_point_in_water(&self, norm_x: f64, z: f64, time: f64) -> bool {
        let Some(wz) = self.water_zone() else {
            return false;
        };
        if wz.mode == WaterMode::All {
            return true;
        }
        z >= self.shore_z_at(norm_x, time)
    }
}

#[derive(Clone, Debug)]
pub struct PerspectiveGroundSpace {
    pub space_kind: String,
    pub horizon: f64,
    pub floor_bottom: f64,
    pub persp: f64,
    pub scale_min: f64,
    pub scale_max: f64,
    pub water_zone: Option<WaterZone>,
    pub perches: Vec<StagePerch>,
}

impl Default for PerspectiveGroundSpace {
    fn default() -> Self {
        PerspectiveGroundSpace {
            space_kind: "perspective_ground".to_string(),
            horizon: YARD_TOP,
            floor_bottom: YARD_BOT,
            persp: PERSP,
            scale_min: 0.42,
            scale_max: 1.2,
            water_zone: None,
            perches: Vec::new(),
        }
    }
}

impl SceneSpace for PerspectiveGroundSpace {
    fn kind(&self) -> &str {
        &self.space_kind
    }

    fn horizon_y(&self) -> f64 {
        self.horizon
    }

    fn floor_bottom_y(&self) -> f64 {
        self.floor_bottom
    }

    fn perspective_pow(&self) -> f64 {
        self.persp
    }

    fn z_to_screen_y(&self, z: f64, css_h: f64) -> f64 {
        css_h
            * (self.horizon
                + z.clamp(0.0, 1.0).powf(self.persp) * (self.floor_bottom - self.horizon))
    }

    fn screen_y_to_z(&self, screen_y: f64, css_h: f64) -> f64 {
        let span = (self.floor_bottom - self.horizon).max(0.05);
        let norm = clamp((screen_y / css_h.max(1.0) - self.horizon) / span, 0.06, 0.96);
        norm.powf(1.0 / self.persp)
    }

    fn z_slope(&self, z: f64) -> f64 {
        (self.persp * z.max(0.04).powf(self.persp - 1.0)).max(0.32)
    }

    fn actor_scale_px(&self, css_w: f64, css_h: f64, z: f64, size: f64) -> f64 {
        let base = (css_w * 0.19).min(css_h * 0.34);
        let min_s = 44.0_f64.min(css_h * 0.28).min(css_w * 0.22);
        let max_s = 230.0_f64.min(css_h * 0.44).min(css_w * 0.35);
        let clamped = clamp(base, min_s, max_s.max(min_s));
        clamped * size * (self.scale_min + z.clamp(0.0, 1.0) * (self.scale_max - self.scale_min))
    }

    fn water_zone(&self) -> Option<&WaterZone> {
        self.water_zone.as_ref()
    }

    fn perches(&self) -> &[StagePerch] {
        &self.perches
    }
}

#[derive(Clone, Debug)]
pub struct Particle {
    pub col_x: f64,
    pub row_y: f64,
    pub ch: char,
    pub age: f64,
    pub max_age: f64,
    pub is_accent: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct BallProp {
    pub active: bool,
    pub x: f64,
    pub z: f64,
    pub h: f64,
    pub vx: f64,
    pub vz: f64,
    pub vh: f64,
    pub caught_by: Option<usize>,
    pub presented: bool,
    pub age: f64,
}

impl BallProp {
    pub fn new() -> Self {
        BallProp {
            active: false,
            x: 0.5,
            z: 0.9,
            h: 0.0,
            vx: 0.0,
            vz: 0.0,
            vh: 0.0,
            caught_by: None,
            presented: false,
            age: 0.0,
        }
    }

    pub fn toss(&mut self, x: f64, z: f64) {
        let (sx, sz, t, g) = (0.5, 0.98, 0.52, 1.65);
        let x = x.clamp(0.15, 0.85);
        let z = z.clamp(0.24, 0.85);
        self.active = true;
        self.caught_by = None;
        self.presented = false;
        self.age = 0.0;
        self.x = sx;
        self.z = sz;
        self.h = 0.16;
        self.vx = (x - sx) / t;
        self.vz = (z - sz) / t;
        self.vh = (0.5 * g * t * t - 0.16) / t;
    }

    pub fn kick(&mut self, vx: f64, vz: f64, vh: f64) {
        if !self.active {
            return;
        }
        self.caught_by = None;
        self.presented = false;
        self.vx = vx;
        self.vz = vz;
        self.vh = vh;
        self.age = 0.0;
    }

    pub fn update(&mut self, dt: f64) {
        if !self.active || self.caught_by.is_some() {
            return;
        }
        self.age += dt;
        self.vh -= 1.65 * dt;
        self.x += self.vx * dt;
        self.z += self.vz * dt;
        self.h += self.vh * dt;
        if self.x < 0.08 {
            self.x = 0.08;
            self.vx = self.vx.abs() * 0.55;
        }
        if self.x > 0.92 {
            self.x = 0.92;
            self.vx = -self.vx.abs() * 0.55;
        }
        if self.z < 0.08 {
            self.z = 0.08;
            self.vz = self.vz.abs() * 0.3;
        }
        if self.z > 0.94 {
            self.z = 0.94;
            self.vz = -self.vz.abs() * 0.55;
        }
        if self.h <= 0.0 {
            self.h = 0.0;
            self.vh = self.vh.abs() * 0.48;
            let drag = (-3.4 * dt).exp();
            self.vx *= drag;
            self.vz *= drag;
            if self.vh < 0.06 {
                self.vh = 0.0;
            }
        }
        if self.age > 14.0 {
            self.active = false;
        }
    }

    pub fn render(
        &self,
        grid: &mut Grid,
        viewport: &Viewport,
        space: &dyn SceneSpace,
        lighting: &SceneLighting,
    ) {
        if !self.active {
            return;
        }
        let col = (self.x * viewport.cols as f64).round() as i64;
        let base_h = viewport.rows as f64 * viewport.cell_h;
        let ground_y = space.z_to_screen_y(self.z, base_h);
        let scale = space.actor_scale_px(viewport.css_w, viewport.css_h, self.z, 1.0);
        let row = ((ground_y - self.h * scale * 0.9) / viewport.cell_h).round() as i64;
        let ch = if self.caught_by.is_some() { 'o' } else { 'O' };
        let depth = if self.caught_by.is_some() {
            0.5
        } else {
            depth_for_z(self.z) + 0.5
        };
        grid.write(col, row, ch, lighting.ball, depth);
    }
}
