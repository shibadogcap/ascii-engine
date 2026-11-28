use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;

use crate::backgrounds::astronomy::{apply_time, compute_astro, now_ms, Astro};
use crate::backgrounds::weather::{self, Kind as WKind, Weather};
use crate::core::background::{BackgroundConfig, SceneBackground};
use crate::core::grid::Grid;
use crate::core::matcher::glyph_for;
use crate::core::math::{clamp, lerp_rgb, mulberry32, Rgb};
use crate::core::scene::{depth_for_z, SceneLighting, SceneSpace, StagePerch, WaterZone};
use crate::data::spec::{
    parse_hex_color, BackgroundLayerSpec, BackgroundSpecV1, BackgroundThemeColorsSpec,
    HillCurveSpec,
};

#[derive(Clone, Debug)]
pub struct DataSpace {
    pub kind: String,
    pub horizon: f64,
    pub floor_bottom: f64,
    pub persp: f64,
    pub scale_min: f64,
    pub scale_max: f64,
    pub water: Option<WaterZone>,
    pub perches: Vec<StagePerch>,
}

impl SceneSpace for DataSpace {
    fn kind(&self) -> &str {
        &self.kind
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
        css_h * (self.horizon + z.clamp(0.0, 1.0).powf(self.persp) * (self.floor_bottom - self.horizon))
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
        self.water.as_ref()
    }

    fn perches(&self) -> &[StagePerch] {
        &self.perches
    }
}

#[derive(Clone, Debug)]
struct ResolvedPalette {
    is_dark: bool,
    bg: Rgb,
    sky_top: Rgb,
    sky_mid: Rgb,
    sky_horizon: Rgb,
    light_dir: [f64; 3],
    rim_color: Rgb,
    rim_strength: f64,
    mono_ink: Rgb,
    mono_mid: Rgb,
    mono_muted: Rgb,
    mono_accent: Rgb,
    cloud_light: Rgb,
    cloud_shade: Rgb,
    celestial: Rgb,
    celestial_glow: Rgb,
    accent_far: Rgb,
    accent_near: Rgb,
    ground: Rgb,
    mote: Rgb,
    shadow: Rgb,
    ball: Rgb,
}

fn normalize_palette(
    day_spec: &BackgroundThemeColorsSpec,
    src: Option<&BackgroundThemeColorsSpec>,
    theme_key: &str,
) -> ResolvedPalette {
    let s = src.unwrap_or(day_spec);
    let derived_night = src.is_none() && theme_key == "night";
    let derived_sunset = src.is_none() && theme_key == "sunset";

    let mut is_dark = s.is_dark;
    let mut bg = s.background_rgb;
    let mut mono_ink = s.mono_ink;
    if derived_night {
        bg = (11, 16, 27);
        is_dark = true;
        mono_ink = (224, 230, 242);
    } else if derived_sunset {
        bg = lerp_rgb(day_spec.background_rgb, (240, 130, 78), 0.25);
    }

    let sky_top_raw = s.sky_top.unwrap_or(if is_dark { (30, 42, 72) } else { (80, 140, 200) });
    let sky_mid_raw = s.sky_mid.unwrap_or_else(|| lerp_rgb(sky_top_raw, (140, 170, 200), 0.5));
    let sky_hor_raw = s.sky_horizon.unwrap_or(sky_mid_raw);

    let sky_top = if derived_night { lerp_rgb(sky_top_raw, (18, 26, 54), 0.55) } else { sky_top_raw };
    let sky_mid = if derived_night { lerp_rgb(sky_mid_raw, (26, 40, 76), 0.55) } else { sky_mid_raw };
    let sky_horizon = if derived_sunset {
        lerp_rgb(sky_hor_raw, (240, 136, 78), 0.45)
    } else {
        sky_hor_raw
    };

    ResolvedPalette {
        is_dark,
        bg,
        sky_top,
        sky_mid,
        sky_horizon,
        light_dir: s.light_dir.unwrap_or(if is_dark {
            [-0.46, 0.68, 0.56]
        } else {
            [-0.34, 0.78, 0.52]
        }),
        rim_color: s.rim_color.unwrap_or(if is_dark {
            (174, 208, 248)
        } else {
            (255, 250, 238)
        }),
        rim_strength: s.rim_strength.unwrap_or(if is_dark { 0.45 } else { 0.22 }),
        mono_ink,
        mono_mid: s.mono_mid.unwrap_or_else(|| lerp_rgb(mono_ink, sky_top, 0.45)),
        mono_muted: s.mono_muted.unwrap_or_else(|| lerp_rgb(mono_ink, sky_mid, 0.65)),
        mono_accent: s.mono_accent.unwrap_or((200, 120, 64)),
        cloud_light: s.cloud_light.unwrap_or((200, 215, 228)),
        cloud_shade: s.cloud_shade.unwrap_or((120, 150, 184)),
        celestial: s.celestial.unwrap_or(if is_dark { (244, 242, 222) } else { (234, 188, 72) }),
        celestial_glow: s.celestial_glow.unwrap_or((190, 180, 140)),
        accent_far: s.accent_far.unwrap_or((128, 166, 188)),
        accent_near: s.accent_near.unwrap_or((104, 148, 114)),
        ground: s.ground.unwrap_or((144, 164, 138)),
        mote: s.mote.unwrap_or((228, 196, 140)),
        shadow: s.shadow.unwrap_or(if is_dark { (4, 6, 12) } else { (134, 148, 138) }),
        ball: s.ball.unwrap_or(if is_dark { (236, 166, 92) } else { (192, 76, 52) }),
    }
}

struct Star {
    x: f64,
    y: f64,
    phase: f64,
    bright: f64,
}

struct Firefly {
    x: f64,
    y: f64,
    phase: f64,
    speed: f64,
}

struct Speck {
    x: f64,
    z: f64,
    ch: char,
}

struct SnowPatch {
    x: f64,
    z: f64,
    age: f64,
    hold_dur: f64,
    melt_dur: f64,
    ch: char,
}

struct RainRipple {
    x: f64,
    z: f64,
    age: f64,
    max_age: f64,
}

pub struct DataSceneBackground {
    spec: Arc<BackgroundSpecV1>,
    space: DataSpace,
    palettes: HashMap<&'static str, ResolvedPalette>,
    theme_mode: String,
    resolved_theme: &'static str,
    time_str: Option<String>,
    lat: f64,
    lon: f64,
    tz: f64,
    astro: Astro,
    weather_mode: String,
    weather: Weather,
    bg_style: String,
    stars: Vec<Star>,
    fireflies: Vec<Firefly>,
    specks: Vec<Speck>,
    snow_patches: Vec<SnowPatch>,
    snow_spawn_timer: f64,
    rain_ripples: Vec<RainRipple>,
    ripple_spawn_timer: f64,
    shoot_timer: f64,
    shoot_x: f64,
    shoot_y: f64,
    shoot_life: f64,
    rng_seed: u32,
}

fn preset_time_for_theme(theme: &str) -> &'static str {
    match theme {
        "morning" => "06:35",
        "day" => "12:15",
        "sunset" => "16:20",
        _ => "21:00",
    }
}

fn canonical_theme(s: &str) -> Option<&'static str> {
    match s {
        "morning" => Some("morning"),
        "day" => Some("day"),
        "sunset" => Some("sunset"),
        "night" | "dark" => Some("night"),
        "light" => Some("light"),
        _ => None,
    }
}

fn resolve_color_slot(pal: &ResolvedPalette, slot: &str) -> Rgb {
    match slot {
        "skyTop" => pal.sky_top,
        "skyMid" => pal.sky_mid,
        "skyHorizon" => pal.sky_horizon,
        "monoInk" => pal.mono_ink,
        "monoMid" => pal.mono_mid,
        "monoMuted" => pal.mono_muted,
        "monoAccent" => pal.mono_accent,
        "cloudLight" => pal.cloud_light,
        "cloudShade" => pal.cloud_shade,
        "celestial" => pal.celestial,
        "celestialGlow" => pal.celestial_glow,
        "accentFar" => pal.accent_far,
        "accentNear" => pal.accent_near,
        "ground" => pal.ground,
        "mote" => pal.mote,
        _ => pal.ground,
    }
}

fn hash_cell(x: usize, y: usize) -> f64 {
    let mut h = (x.wrapping_add(1) as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y.wrapping_add(1) as u32).wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    (h ^ (h >> 16)) as f64 / 4_294_967_296.0
}

fn sky_wash_glyph(density: f64, col: usize, row: usize) -> char {
    const RAMP: &[char] = &[' ', '.', '\'', ':', ';', '-', '~', '='];
    const BAYER: [f64; 16] = [
        -0.5, 0.0, -0.375, 0.125, 0.25, -0.25, 0.375, -0.125, -0.3125, 0.1875, -0.4375, 0.0625,
        0.4375, -0.0625, 0.3125, -0.1875,
    ];
    let bayer = BAYER[((row & 3) << 2) | (col & 3)];
    let h = (((col.wrapping_mul(73_856_093) ^ row.wrapping_mul(19_349_663)) & 15) as f64) / 16.0 - 0.5;
    let max_idx = RAMP.len() - 1;
    let idx = (density * max_idx as f64 + bayer * 0.68 + h * 0.42).round() as i64;
    if idx <= 0 {
        ' '
    } else if idx as usize >= max_idx {
        RAMP[max_idx]
    } else {
        RAMP[idx as usize]
    }
}

fn cloud_density(nx: f64, ny: f64, t: f64, stretch: f64) -> f64 {
    let x1 = nx * stretch - t * 0.014;
    let y1 = ny * 4.4;
    let n1 = (x1 * 1.9 + (y1 * 1.25).cos()).sin() * (y1 * 1.45 - x1 * 0.6).cos();
    let n2 = (x1 * 4.3 + y1 * 2.1 + 1.4).sin() * 0.45;
    let n3 = (x1 * 8.1 - y1 * 3.8 + 0.7).cos() * 0.2;
    (n1 + n2 + n3) * 0.48 + 0.38
}

fn sample_sky_row_color(pal: &ResolvedPalette, ny: f64) -> Rgb {
    if ny < 0.5 {
        lerp_rgb(pal.sky_top, pal.sky_mid, ny * 2.0)
    } else {
        lerp_rgb(pal.sky_mid, pal.sky_horizon, (ny - 0.5) * 2.0)
    }
}

fn sky_density_curve(top: f64, bot: f64, ny: f64, theme: Option<&str>) -> f64 {
    match theme {
        Some("day") => 0.58 * (1.0 - ny).powf(0.72) + 0.08,
        Some("morning") => {
            if ny < 0.45 {
                0.42 * (1.0 - ny * 1.3) + 0.08
            } else {
                0.1 + ((ny - 0.45) / 0.55).powf(1.15) * 0.44
            }
        }
        Some("sunset") => 0.08 + ny.powf(1.35) * 0.65,
        Some("night") => {
            if ny > 0.45 {
                ((ny - 0.45) / 0.55).powf(1.35) * 0.28
            } else {
                0.0
            }
        }
        _ => top + (bot - top) * ny,
    }
}

impl DataSceneBackground {
    pub fn new(spec: Arc<BackgroundSpecV1>, cfg: &BackgroundConfig) -> Self {
        let _ = parse_hex_color("#000000");
        let space = DataSpace {
            kind: spec.space.kind.clone(),
            horizon: spec.space.horizon_y,
            floor_bottom: spec.space.floor_bottom_y,
            persp: spec.space.persp_pow,
            scale_min: spec.space.scale_min,
            scale_max: spec.space.scale_max,
            water: spec.space.water.clone(),
            perches: spec.space.perches.clone(),
        };

        let day_spec = spec.themes.get("day").expect("day theme required");
        let mut palettes = HashMap::new();
        for key in ["morning", "day", "sunset", "night", "light"] {
            palettes.insert(key, normalize_palette(day_spec, spec.themes.get(key), key));
        }

        let lat = cfg.lat;
        let lon = cfg.lon;
        let tz = cfg.tz;
        let theme_mode = cfg
            .theme
            .as_deref()
            .or(spec.default_theme.as_deref())
            .unwrap_or("auto")
            .to_string();

        let ms = match &cfg.time {
            Some(t) => apply_time(now_ms(), t, tz),
            None => match canonical_theme(&theme_mode) {
                Some("light") | None => now_ms(),
                Some(t) => apply_time(now_ms(), preset_time_for_theme(t), tz),
            },
        };
        let astro = compute_astro(ms, lat, lon, tz);
        let resolved_theme = match canonical_theme(&theme_mode) {
            Some(t) => t,
            None => {
                if spec.astronomy.enabled {
                    astro.theme
                } else {
                    "day"
                }
            }
        };

        let weather_mode = cfg
            .weather
            .as_deref()
            .unwrap_or(&spec.weather.default_mode)
            .to_string();
        let weather = if !spec.weather.enabled {
            weather::manual(WKind::Clear)
        } else if let Some(kind) = weather::parse_kind(&weather_mode) {
            weather::manual(kind)
        } else if cfg.skip_live_weather {
            weather::manual(WKind::Clear)
        } else {
            weather::fetch(lat, lon).unwrap_or_else(|| weather::manual(WKind::Clear))
        };

        let mut rng = mulberry32(0x517c_c1b7);
        let mut stars = Vec::with_capacity(42);
        for _ in 0..42 {
            stars.push(Star {
                x: rng(),
                y: rng() * 0.44,
                phase: rng() * std::f64::consts::TAU,
                bright: 0.35 + rng() * 0.65,
            });
        }
        let mut fireflies = Vec::with_capacity(24);
        for _ in 0..24 {
            fireflies.push(Firefly {
                x: 0.06 + rng() * 0.88,
                y: 0.25 + rng() * 0.58,
                phase: rng() * std::f64::consts::TAU,
                speed: 0.4 + rng() * 0.65,
            });
        }
        let mut specks = Vec::with_capacity(28);
        for _ in 0..28 {
            specks.push(Speck {
                x: 0.04 + rng() * 0.92,
                z: 0.04 + rng() * 0.92,
                ch: if rng() > 0.35 { '.' } else { ',' },
            });
        }

        Self {
            spec,
            space,
            palettes,
            theme_mode,
            resolved_theme,
            time_str: cfg.time.clone(),
            lat,
            lon,
            tz,
            astro,
            weather_mode,
            weather,
            bg_style: cfg.bg_style.clone(),
            stars,
            fireflies,
            specks,
            snow_patches: Vec::new(),
            snow_spawn_timer: 0.15,
            rain_ripples: Vec::new(),
            ripple_spawn_timer: 0.2,
            shoot_timer: 4.5,
            shoot_x: 0.72,
            shoot_y: 0.08,
            shoot_life: -1.0,
            rng_seed: 0x9abc_def0,
        }
    }

    fn next_rand(&mut self) -> f64 {
        let mut rng = mulberry32(self.rng_seed);
        self.rng_seed = self.rng_seed.wrapping_add(0x6d2b_79f5).max(1);
        rng()
    }

    fn active_palette(&self) -> &ResolvedPalette {
        self.palettes
            .get(self.resolved_theme)
            .unwrap_or_else(|| self.palettes.get("day").expect("day palette"))
    }
}

impl SceneBackground for DataSceneBackground {
    fn id(&self) -> &str {
        &self.spec.id
    }

    fn tick(&mut self, dt: f64) {
        if dt <= 0.0 {
            return;
        }
        if self.shoot_life >= 0.0 {
            self.shoot_life += dt;
            if self.shoot_life > 0.85 {
                self.shoot_life = -1.0;
                self.shoot_timer = 9.0 + self.next_rand() * 10.0;
            }
        } else {
            self.shoot_timer -= dt;
            if self.shoot_timer <= 0.0 {
                self.shoot_x = 0.28 + self.next_rand() * 0.56;
                self.shoot_y = 0.04 + self.next_rand() * 0.18;
                self.shoot_life = 0.0;
            }
        }

        if self.spec.weather.enabled {
            let kind = self.weather.kind;
            if kind == WKind::Snow {
                self.snow_spawn_timer -= dt;
                if self.snow_spawn_timer <= 0.0 && self.snow_patches.len() < 68 {
                    self.snow_spawn_timer = 0.16 + self.next_rand() * 0.22;
                    let ch = {
                        let r = self.next_rand();
                        if r > 0.55 { '*' } else if r > 0.25 { '+' } else { 'o' }
                    };
                    let patch = SnowPatch {
                        x: 0.03 + self.next_rand() * 0.94,
                        z: 0.04 + self.next_rand() * 0.92,
                        age: 0.0,
                        hold_dur: 4.0 + self.next_rand() * 4.2,
                        melt_dur: 2.5 + self.next_rand() * 2.2,
                        ch,
                    };
                    self.snow_patches.push(patch);
                }
            }
            let melt_rate = match kind {
                WKind::Rain => 2.2,
                WKind::Clear => 1.35,
                _ => 1.0,
            };
            for p in &mut self.snow_patches {
                let mult = if p.age >= p.hold_dur {
                    melt_rate
                } else if kind == WKind::Snow {
                    1.0
                } else {
                    1.4
                };
                p.age += dt * mult;
            }
            self.snow_patches.retain(|p| p.age < p.hold_dur + p.melt_dur);

            if kind == WKind::Rain {
                self.ripple_spawn_timer -= dt;
                if self.ripple_spawn_timer <= 0.0 && self.rain_ripples.len() < 10 {
                    self.ripple_spawn_timer = 0.22 + self.next_rand() * 0.34;
                    let rip = RainRipple {
                        x: 0.05 + self.next_rand() * 0.9,
                        z: 0.08 + self.next_rand() * 0.86,
                        age: 0.0,
                        max_age: 0.48 + self.next_rand() * 0.22,
                    };
                    self.rain_ripples.push(rip);
                }
            }
            for r in &mut self.rain_ripples {
                r.age += dt;
            }
            self.rain_ripples.retain(|r| r.age < r.max_age);
        }
    }

    fn lighting(&self) -> SceneLighting {
        let pal = self.active_palette();
        let light_dir = if self.spec.astronomy.enabled && self.resolved_theme != "light" {
            self.astro.light_dir
        } else {
            pal.light_dir
        };
        SceneLighting {
            theme_id: self.resolved_theme.to_string(),
            is_dark: pal.is_dark,
            bg: pal.bg,
            light_dir,
            rim_color: pal.rim_color,
            rim_strength: pal.rim_strength,
            mono_ink: pal.mono_ink,
            mono_mid: pal.mono_mid,
            mono_muted: pal.mono_muted,
            mono_accent: pal.mono_accent,
            shadow: pal.shadow,
            ball: pal.ball,
        }
    }

    fn space(&self) -> &dyn SceneSpace {
        &self.space
    }

    fn day_phase(&self) -> &str {
        if self.resolved_theme == "light" {
            self.astro.theme
        } else {
            self.resolved_theme
        }
    }

    fn clear_color(&self) -> Rgb {
        self.active_palette().bg
    }

    fn on_cycle_theme(&mut self) -> bool {
        let next = match self.resolved_theme {
            "day" => "sunset",
            "sunset" => "night",
            "night" => "morning",
            "morning" => "light",
            _ => "day",
        };
        self.resolved_theme = next;
        self.theme_mode = next.to_string();
        let time_str = self
            .time_str
            .clone()
            .unwrap_or_else(|| preset_time_for_theme(next).to_string());
        let ms = apply_time(now_ms(), &time_str, self.tz);
        self.astro = compute_astro(ms, self.lat, self.lon, self.tz);
        true
    }

    fn on_cycle_weather(&mut self) -> bool {
        if !self.spec.weather.enabled {
            return false;
        }
        let next_kind = match self.weather.kind {
            WKind::Clear => WKind::Cloudy,
            WKind::Cloudy => WKind::Rain,
            WKind::Rain => WKind::Snow,
            WKind::Snow => WKind::Clear,
        };
        self.weather = weather::manual(next_kind);
        self.weather_mode = format!("{:?}", next_kind).to_lowercase();
        true
    }

    fn on_refresh_weather(&mut self) {
        if !self.spec.weather.enabled {
            return;
        }
        if let Some(w) = weather::fetch(self.lat, self.lon) {
            self.weather = w;
        }
    }

    fn debug_info(&self) -> Option<String> {
        Some(format!(
            "bg={} theme={} sun_alt={:.2} sun_x={:.2} weather={:?} cloud={:.2}",
            self.spec.id,
            self.resolved_theme,
            self.astro.sun.alt,
            self.astro.sun.x,
            self.weather.kind,
            self.weather.cloud
        ))
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn render(&mut self, grid: &mut Grid, t: f64) {
        if self.bg_style == "none" {
            return;
        }
        let cols = grid.cols;
        let rows = grid.rows;
        if cols < 4 || rows < 4 {
            return;
        }
        let pal = self.active_palette().clone();
        let theme = self.resolved_theme;
        let horizon_y = self.space.horizon_y();
        let horizon_row = ((rows as f64 * horizon_y).round() as usize).clamp(4, rows.saturating_sub(4));
        let aspect = (cols as f64 * 0.58) / rows.max(1) as f64;

        if self.bg_style == "minimal" {
            if !self.spec.layers.is_empty() && theme != "light" {
                for row in 0..horizon_row {
                    let ny = row as f64 / (horizon_row.saturating_sub(1)).max(1) as f64;
                    let row_rgb = sample_sky_row_color(&pal, ny);
                    let d = match theme {
                        "day" => (1.0 - ny) * 0.24,
                        "sunset" => ny * 0.3,
                        "morning" => {
                            if ny > 0.55 {
                                (ny - 0.55) * 0.55
                            } else {
                                (0.55 - ny) * 0.28
                            }
                        }
                        _ => ny * 0.14,
                    };
                    if d < 0.04 {
                        continue;
                    }
                    for col in 0..cols {
                        let ch = sky_wash_glyph(d, col, row);
                        if ch != ' ' {
                            grid.write(col as i64, row as i64, ch, row_rgb, 99.5);
                        }
                    }
                }
            }
            for col in (2..cols.saturating_sub(2)).step_by(3) {
                grid.write(col as i64, horizon_row as i64, '-', pal.ground, 97.0);
            }
            if !self.spec.layers.is_empty() {
                for sp in &self.specks {
                    let c = (sp.x * cols as f64).floor() as i64;
                    let r = ((horizon_y + sp.z * (0.88 - horizon_y)) * rows as f64).floor() as i64;
                    grid.write(c, r, sp.ch, pal.ground, 96.0);
                }
            }
            return;
        }

        if self.bg_style == "line" {
            for col in (2..cols.saturating_sub(2)).step_by(2) {
                grid.write(col as i64, horizon_row as i64, '-', pal.mono_muted, 96.0);
            }
            return;
        }

        let has_clouds = self
            .spec
            .layers
            .iter()
            .any(|l| matches!(l, BackgroundLayerSpec::Clouds { .. }));
        let has_sky = self
            .spec
            .layers
            .iter()
            .any(|l| matches!(l, BackgroundLayerSpec::SkyGradient { .. }));

        for layer in &self.spec.layers {
            match layer {
                BackgroundLayerSpec::SkyGradient {
                    use_time_curves,
                    density_top,
                    density_bottom,
                } => {
                    if has_clouds {
                        continue;
                    }
                    for row in 0..horizon_row {
                        let ny = row as f64 / horizon_row.saturating_sub(1).max(1) as f64;
                        let rgb = sample_sky_row_color(&pal, ny);
                        let d = sky_density_curve(
                            *density_top,
                            *density_bottom,
                            ny,
                            if *use_time_curves { Some(theme) } else { None },
                        );
                        if d < 0.03 {
                            continue;
                        }
                        for col in 0..cols {
                            let ch = sky_wash_glyph(d, col, row);
                            if ch != ' ' {
                                grid.write(col as i64, row as i64, ch, rgb, 99.5);
                            }
                        }
                    }
                }

                BackgroundLayerSpec::Stars {
                    count,
                    shooting_star,
                    themes,
                } => {
                    let allowed = themes
                        .as_ref()
                        .is_none_or(|ts| ts.iter().any(|x| x == theme));
                    if !allowed && self.astro.night <= 0.2 {
                        continue;
                    }
                    let star_vis = if theme == "night" {
                        self.astro.night.max(0.75)
                    } else {
                        self.astro.night.max(0.32)
                    };
                    let limit = (((*count).min(self.stars.len())) as f64 * star_vis).round() as usize;
                    for st in self.stars.iter().take(limit) {
                        if theme == "sunset" && st.y > 0.24 {
                            continue;
                        }
                        let col = (st.x * cols as f64).floor() as usize;
                        let row = (st.y * rows as f64).floor() as usize;
                        if row >= horizon_row.saturating_sub(1) {
                            continue;
                        }
                        let tw = 0.5 + 0.5 * (t * (0.65 + st.bright * 0.45) + st.phase).sin();
                        let ch = if tw * st.bright > 0.8 {
                            '*'
                        } else if tw * st.bright > 0.55 {
                            '+'
                        } else if tw * st.bright > 0.28 {
                            '.'
                        } else {
                            '\''
                        };
                        let dim = (0.45 + 0.55 * tw) * if theme == "night" { 1.0 } else { 0.72 };
                        let sc = pal.celestial;
                        grid.write(
                            col as i64,
                            row as i64,
                            ch,
                            (
                                (sc.0 as f64 * dim).round() as u8,
                                (sc.1 as f64 * dim).round() as u8,
                                (sc.2 as f64 * dim).round() as u8,
                            ),
                            96.0,
                        );
                    }
                    if *shooting_star && theme == "night" && self.shoot_life >= 0.0 {
                        let p = self.shoot_life / 0.85;
                        let hx = self.shoot_x - p * 0.22;
                        let hy = self.shoot_y + p * 0.14;
                        for (k, ch) in ['*', '-', '~', '.'].iter().enumerate() {
                            let col = ((hx + k as f64 * 0.016) * cols as f64).round() as i64;
                            let row = ((hy - k as f64 * 0.01) * rows as f64).round() as i64;
                            if row >= 0 && (row as usize) < horizon_row.saturating_sub(2) {
                                grid.write(col, row, *ch, pal.celestial, 94.0);
                            }
                        }
                    }
                }

                BackgroundLayerSpec::Celestial {
                    sun,
                    moon,
                    fixed_sun,
                    fixed_moon,
                } => {
                    if theme == "light" {
                        continue;
                    }
                    if *sun && (fixed_sun.is_some() || (self.astro.sun.visible && self.astro.sun.alt > -4.5)) {
                        let (cx, cy) = match fixed_sun {
                            Some([x, y]) => (*x, *y),
                            None => (self.astro.sun.x, self.astro.sun.y * horizon_y),
                        };
                        let low_sun = clamp(1.0 - self.astro.sun.alt / 18.0, 0.0, 1.0);
                        let rad = 0.048 + low_sun * 0.032;
                        let glow_r = rad * (1.85 + low_sun * 0.65);
                        let min_c = ((cx - glow_r / aspect) * cols as f64).floor().max(0.0) as usize;
                        let max_c = (((cx + glow_r / aspect) * cols as f64).ceil() as usize).min(cols - 1);
                        let min_r = ((cy - glow_r) * rows as f64).floor().max(0.0) as usize;
                        let max_r = (((cy + glow_r) * rows as f64).ceil() as usize).min(horizon_row - 1);
                        for row in min_r..=max_r {
                            let dy = (row as f64 + 0.5) / rows as f64 - cy;
                            for col in min_c..=max_c {
                                let dx = ((col as f64 + 0.5) / cols as f64 - cx) * aspect;
                                let dist = (dx * dx + dy * dy).sqrt();
                                if dist > glow_r {
                                    continue;
                                }
                                if dist < rad {
                                    let core = 1.0 - dist / rad;
                                    let ch = if core > 0.55 { '@' } else if core > 0.25 { '8' } else { 'o' };
                                    grid.write(col as i64, row as i64, ch, pal.celestial, 95.0);
                                } else {
                                    let halo = 1.0 - (dist - rad) / (glow_r - rad);
                                    if halo > if theme == "day" { 0.36 } else { 0.18 } {
                                        let ch = if halo > 0.62 { ':' } else if halo > 0.36 { '.' } else { '\'' };
                                        grid.write(col as i64, row as i64, ch, pal.celestial_glow, 97.5);
                                    }
                                }
                            }
                        }
                    }
                    if *moon && (fixed_moon.is_some() || (self.astro.moon.visible && self.astro.moon.alt > -2.5)) {
                        let (cx, cy) = match fixed_moon {
                            Some([x, y]) => (*x, *y),
                            None => (self.astro.moon.x, self.astro.moon.y * horizon_y),
                        };
                        let is_day_moon = theme == "day" || theme == "morning";
                        let rad = if is_day_moon { 0.044 } else { 0.056 };
                        let glow_r = if is_day_moon { rad * 1.15 } else { rad * 2.1 };
                        let elong = self.astro.moon_phase * std::f64::consts::TAU;
                        let (sun_x, sun_z) = (elong.sin(), -elong.cos());
                        let min_c = ((cx - glow_r / aspect) * cols as f64).floor().max(0.0) as usize;
                        let max_c = (((cx + glow_r / aspect) * cols as f64).ceil() as usize).min(cols - 1);
                        let min_r = ((cy - glow_r) * rows as f64).floor().max(0.0) as usize;
                        let max_r = (((cy + glow_r) * rows as f64).ceil() as usize).min(horizon_row - 1);
                        let moon_lit = match theme {
                            "night" => pal.celestial,
                            "sunset" => (244, 232, 214),
                            _ => pal.cloud_shade,
                        };
                        let moon_glow = if theme == "night" { pal.celestial_glow } else { pal.sky_mid };
                        for row in min_r..=max_r {
                            let dy = (row as f64 + 0.5) / rows as f64 - cy;
                            for col in min_c..=max_c {
                                let dx = ((col as f64 + 0.5) / cols as f64 - cx) * aspect;
                                let dist = (dx * dx + dy * dy).sqrt();
                                if dist > glow_r {
                                    continue;
                                }
                                if dist <= rad {
                                    let sx = dx / rad;
                                    let sy = dy / rad;
                                    let sz = (1.0 - sx * sx - sy * sy).max(0.0).sqrt();
                                    let lit = sx * sun_x + sz * sun_z;
                                    if lit > 0.04 {
                                        let ch = if is_day_moon {
                                            if lit > 0.55 { 'o' } else { ':' }
                                        } else if lit > 0.62 {
                                            '@'
                                        } else if lit > 0.34 {
                                            '8'
                                        } else if lit > 0.16 {
                                            'S'
                                        } else {
                                            'o'
                                        };
                                        grid.write(col as i64, row as i64, ch, moon_lit, 95.0);
                                    } else if !is_day_moon && theme == "night" && dist > rad * 0.78 && (col + row) % 2 == 0 {
                                        grid.write(col as i64, row as i64, '.', moon_glow, 97.5);
                                    }
                                } else if !is_day_moon && self.astro.moon_illum > 0.12 && (col + row) % 2 == 0 {
                                    let g = (1.0 - (dist - rad) / (glow_r - rad)).max(0.0)
                                        * (0.4 + 0.6 * self.astro.moon_illum);
                                    if g > 0.28 {
                                        grid.write(
                                            col as i64,
                                            row as i64,
                                            if g > 0.58 { ':' } else { '.' },
                                            moon_glow,
                                            97.5,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }

                BackgroundLayerSpec::Clouds {
                    stretch,
                    threshold_offset,
                } => {
                    let st = stretch.unwrap_or(if theme == "sunset" || theme == "morning" {
                        1.55
                    } else {
                        2.2
                    });
                    let base_thr = match theme {
                        "day" => 0.46,
                        "sunset" => 0.53,
                        "morning" => 0.54,
                        _ => 0.68,
                    } + threshold_offset;
                    let shift = match self.weather.kind {
                        WKind::Rain => -0.22,
                        WKind::Cloudy => -0.17,
                        WKind::Snow => -0.15,
                        WKind::Clear => (0.25 - self.weather.cloud) * 0.12,
                    };
                    let thr = clamp(base_thr + shift, 0.24, 0.76);
                    let ramp = [
                        pal.cloud_shade,
                        lerp_rgb(pal.cloud_shade, pal.cloud_light, 0.25),
                        lerp_rgb(pal.cloud_shade, pal.cloud_light, 0.5),
                        lerp_rgb(pal.cloud_shade, pal.cloud_light, 0.75),
                        pal.cloud_light,
                    ];
                    let carve_bright = (theme == "day" || theme == "morning") && self.weather.kind == WKind::Clear;
                    for row in 0..horizon_row {
                        let ny = row as f64 / horizon_row.saturating_sub(1).max(1) as f64;
                        let band_mask = ((ny * 1.12).min(1.0) * std::f64::consts::PI).sin();
                        let row_sky = sample_sky_row_color(&pal, ny);
                        let mut sky_density = if has_sky {
                            let mut s = sky_density_curve(0.45, 0.12, ny, Some(theme));
                            if matches!(self.weather.kind, WKind::Rain | WKind::Cloudy) {
                                s *= 0.65;
                            }
                            s
                        } else {
                            0.0
                        };
                        let _ = &mut sky_density;
                        for col in 0..cols {
                            let nx = col as f64 / cols as f64;
                            let raw_cloud = if band_mask >= 0.14 || self.weather.kind != WKind::Clear {
                                cloud_density(nx, ny, t, st) * (0.62 + 0.38 * band_mask.max(0.2))
                            } else {
                                0.0
                            };
                            if raw_cloud > thr {
                                let strength = ((raw_cloud - thr) / (1.0 - thr)).min(1.0);
                                if carve_bright {
                                    if ny > 0.44 || strength < 0.42 {
                                        let rw = if strength < 0.42 {
                                            0.24 + (0.42 - strength) * 0.5
                                        } else {
                                            (ny - 0.38) * 0.65
                                        };
                                        let ch = glyph_for(rw.min(0.46), col, row);
                                        if ch != ' ' {
                                            grid.write(
                                                col as i64,
                                                row as i64,
                                                ch,
                                                ramp[if ny > 0.55 { 0 } else { 1 }],
                                                97.0,
                                            );
                                        }
                                    }
                                    continue;
                                } else {
                                    let lit_bias = if self.weather.kind == WKind::Rain {
                                        strength * 0.22
                                    } else if theme == "sunset" {
                                        ny * 0.68 + strength * 0.45
                                    } else {
                                        (1.0 - ny) * 0.55 + strength * 0.55
                                    };
                                    let tidx = (lit_bias * 4.0).round().clamp(0.0, 4.0) as usize;
                                    let max_w = match self.weather.kind {
                                        WKind::Rain => 0.54,
                                        WKind::Cloudy => 0.46,
                                        _ if theme == "sunset" => 0.66,
                                        _ if theme == "light" => 0.34,
                                        _ => 0.36,
                                    };
                                    let ch = glyph_for(strength * max_w, col, row);
                                    if ch != ' ' {
                                        grid.write(col as i64, row as i64, ch, ramp[tidx], 97.0);
                                        continue;
                                    }
                                }
                            }
                            if sky_density > 0.03 {
                                let ch = sky_wash_glyph(sky_density, col, row);
                                if ch != ' ' {
                                    grid.write(col as i64, row as i64, ch, row_sky, 99.5);
                                }
                            }
                        }
                    }
                }

                BackgroundLayerSpec::Hills {
                    far,
                    near,
                    crest_glyphs,
                    fill_far,
                    fill_near,
                } => {
                    let eval = |c: &HillCurveSpec, nx: f64| {
                        (nx * c.freq1 + c.phase1).sin() * c.amp1
                            + (nx * c.freq2 + c.phase2).cos() * c.amp2
                            + c.base
                    };
                    for col in 0..cols {
                        let nx = col as f64 / cols as f64;
                        let far_top = (((horizon_y - eval(far, nx)) * rows as f64).floor() as usize).max(2);
                        let near_top = near
                            .as_ref()
                            .map(|n| (((horizon_y - eval(n, nx)) * rows as f64).floor() as usize).max(2))
                            .unwrap_or(horizon_row);
                        for row in far_top..horizon_row {
                            let is_near = row >= near_top;
                            let hcol = if is_near { pal.accent_near } else { pal.accent_far };
                            let ch = if row == near_top || row == far_top {
                                if col % 3 == 0 { crest_glyphs[0] } else { crest_glyphs[1] }
                            } else if is_near {
                                fill_near[(row + col) % 2]
                            } else {
                                *fill_far
                            };
                            grid.write(
                                col as i64,
                                row as i64,
                                ch,
                                hcol,
                                if is_near { 92.0 } else { 95.0 },
                            );
                        }
                    }
                }

                BackgroundLayerSpec::WaterSurface {
                    surface_y,
                    wave_amp,
                    wave_freq,
                    caustic_rays,
                    ray_count,
                    color_slot,
                } => {
                    let surf_row = ((rows as f64 * surface_y).round() as usize)
                        .clamp(2, rows.saturating_sub(6));
                    let wc = resolve_color_slot(&pal, color_slot);
                    for col in 0..cols {
                        let w = ((col as f64 * wave_freq + t * 1.9).sin() * wave_amp).round() as i64;
                        let r = surf_row as i64 + w;
                        let ch = if (col + (t * 3.0).floor() as usize) % 3 == 0 { '~' } else { '-' };
                        grid.write(col as i64, r, ch, pal.celestial, 93.0);
                        if (r + 1) < rows as i64 {
                            grid.write(col as i64, r + 1, '.', wc, 96.0);
                        }
                    }
                    if *caustic_rays {
                        let rc = (*ray_count).max(1);
                        let depth_rows = (rows as f64 * 0.48).floor() as usize;
                        for k in 0..rc {
                            let base_x =
                                ((k as f64 + 0.5) / rc as f64 + (t * 0.4 + k as f64).sin() * 0.03)
                                    * cols as f64;
                            for dr in (1..depth_rows).step_by(2) {
                                let c = (base_x + dr as f64 * 0.32).round() as i64;
                                let r = surf_row as i64 + dr as i64;
                                grid.write(
                                    c,
                                    r,
                                    if dr % 4 == 0 { '/' } else { ':' },
                                    pal.celestial_glow,
                                    97.5,
                                );
                            }
                        }
                    }
                }

                BackgroundLayerSpec::TankFrame {
                    hood_height_y,
                    wall_bottom_y,
                    rock_silhouette,
                    caustic_rays,
                    caustic_bed,
                    ray_count,
                    glass_sheen,
                } => {
                    let hood_bot = ((rows as f64 * hood_height_y).round() as usize)
                        .clamp(2, ((rows as f64 * 0.22).floor() as usize).max(2));
                    let left_col = ((cols as f64 * 0.07).round() as usize).clamp(3, cols / 3);
                    let right_col = ((cols as f64 * 0.93).round() as usize)
                        .clamp(left_col + 12, cols.saturating_sub(4));
                    let sand_top = ((rows as f64 * wall_bottom_y.unwrap_or(0.78)).round() as usize)
                        .clamp(hood_bot + 8, rows.saturating_sub(3));
                    let vp_col = cols as f64 * 0.5;
                    let vp_row = ((hood_bot + sand_top) as f64 * 0.48).round() as i64;

                    let frame_col = pal.mono_mid;
                    let dim_frame = pal.mono_muted;
                    let light_bar = pal.celestial;
                    let beam_col = pal.celestial_glow;
                    let water_line = lerp_rgb(pal.celestial, pal.sky_top, 0.45);
                    let sand_col = pal.ground;
                    let rock_far = pal.accent_far;
                    let rock_near = lerp_rgb(pal.accent_far, pal.ground, 0.35);
                    let rock_hi = lerp_rgb(rock_near, pal.celestial, 0.28);
                    let rock_sh = lerp_rgb(pal.shadow, rock_near, 0.45);
                    let canopy_fill = lerp_rgb(pal.shadow, frame_col, 0.52);
                    let outer_wall = lerp_rgb(pal.shadow, dim_frame, 0.38);
                    let light_shift_x = clamp(-pal.light_dir[0] * 0.35, -0.35, 0.35);

                    let span_w = (right_col - left_col) as f64;
                    let lamp_l = left_col + ((span_w * 0.18).floor() as usize).max(3);
                    let lamp_r = right_col - ((span_w * 0.18).floor() as usize).max(3);
                    let vp_hood_span = (vp_row - hood_bot as i64).max(1) as f64;
                    for r in 0..hood_bot.saturating_sub(1) {
                        let t_hood = (hood_bot.saturating_sub(1) - r) as f64 / vp_hood_span;
                        let h_l = (left_col as f64 + (left_col as f64 - vp_col) * t_hood).round() as i64;
                        let h_r = (right_col as f64 + (right_col as f64 - vp_col) * t_hood).round() as i64;
                        grid.write(h_l, r as i64, '\\', frame_col, 93.5);
                        grid.write(h_r, r as i64, '/', frame_col, 93.5);
                        for col in 0..cols {
                            let ci = col as i64;
                            if ci <= h_l || ci >= h_r {
                                if (col + r * 3) % 7 == 0 {
                                    grid.write(ci, r as i64, '.', outer_wall, 99.4);
                                }
                                continue;
                            }
                            if r + 2 == hood_bot && col >= lamp_l && col <= lamp_r {
                                let led_ch = if col == lamp_l || col == lamp_r {
                                    ':'
                                } else if col % 5 == 0 {
                                    '#'
                                } else {
                                    '='
                                };
                                grid.write(ci, r as i64, led_ch, light_bar, 92.2);
                            } else {
                                let rib_l = (lamp_l as f64 - hood_bot.saturating_sub(1 + r) as f64 * 1.5).round() as i64;
                                let rib_r = (lamp_r as f64 + hood_bot.saturating_sub(1 + r) as f64 * 1.5).round() as i64;
                                if r + 2 < hood_bot && (ci == rib_l || ci == rib_r) {
                                    grid.write(ci, r as i64, if ci == rib_l { '\\' } else { '/' }, dim_frame, 94.0);
                                } else {
                                    let ch = sky_wash_glyph(0.2 - (r as f64 / hood_bot.max(1) as f64) * 0.08, col, r);
                                    if ch != ' ' {
                                        let h_ch = if ch == '.' || ch == '\'' { '-' } else { ch };
                                        grid.write(ci, r as i64, h_ch, canopy_fill, 95.2);
                                    }
                                }
                            }
                        }
                    }

                    for col in left_col..=right_col {
                        let in_lamp = col >= lamp_l && col <= lamp_r && col != left_col && col != right_col;
                        let top_ch = if col == left_col || col == right_col {
                            '+'
                        } else if in_lamp {
                            '='
                        } else {
                            '-'
                        };
                        grid.write(
                            col as i64,
                            hood_bot.saturating_sub(1) as i64,
                            top_ch,
                            if in_lamp { light_bar } else { frame_col },
                            93.0,
                        );
                        let bot_ch = if col == left_col || col == right_col { '+' } else { '-' };
                        grid.write(col as i64, sand_top as i64, bot_ch, frame_col, 95.0);
                    }
                    for row in hood_bot..sand_top {
                        grid.write(left_col as i64, row as i64, '|', frame_col, 93.5);
                        grid.write(right_col as i64, row as i64, '|', frame_col, 93.5);
                    }
                    let vp_bot_span = (sand_top as i64 - vp_row).max(1) as f64;
                    for row in (sand_top + 1)..rows {
                        let t_bot = (row - sand_top) as f64 / vp_bot_span;
                        let c_l = (left_col as f64 + (left_col as f64 - vp_col) * t_bot).round() as i64;
                        let c_r = (right_col as f64 + (right_col as f64 - vp_col) * t_bot).round() as i64;
                        grid.write(c_l, row as i64, '/', frame_col, 94.0);
                        grid.write(c_r, row as i64, '\\', frame_col, 94.0);
                    }

                    // Depth-graded underwater atmospheric wash + side glass panels + feathered volumetric god-rays
                    let water_span_rows = sand_top.saturating_sub(hood_bot).max(1) as f64;
                    let rc = if *caustic_rays { (*ray_count).max(1) } else { 0 };
                    let lamp_span = (lamp_r.saturating_sub(lamp_l) as f64).max(6.0);
                    for row in hood_bot..sand_top {
                        let ny = (row - hood_bot) as f64 / water_span_rows;
                        let upper = lerp_rgb(pal.sky_top, pal.sky_mid, clamp(ny * 1.35, 0.0, 1.0));
                        let water_rgb = lerp_rgb(upper, pal.sky_horizon, clamp((ny - 0.3) * 1.35, 0.0, 1.0));
                        let side_water = lerp_rgb(pal.shadow, water_rgb, 0.52);
                        let side_d = clamp(0.18 * (1.0 - ny).powf(0.9) + 0.05, 0.04, 0.22);
                        let dr = (row - hood_bot) as f64;
                        for col in 0..cols {
                            if col == left_col || col == right_col {
                                continue;
                            }
                            if col < left_col || col > right_col {
                                let s_ch = sky_wash_glyph(side_d, col, row);
                                if s_ch != ' ' {
                                    grid.write(col as i64, row as i64, s_ch, side_water, 99.2);
                                }
                                continue;
                            }
                            let mut beam_str = 0.0;
                            for k in 0..rc {
                                let center = lamp_l as f64
                                    + ((k as f64 + 0.5) / rc as f64) * lamp_span
                                    + dr * (0.22 + light_shift_x * 0.4)
                                    + (t * 0.48 + k as f64 * 1.35).sin() * 1.4;
                                let half_w = 1.45 + dr * 0.15;
                                let dist = (col as f64 - center).abs() / half_w;
                                if dist < 1.0 {
                                    beam_str += (1.0 - dist) * (1.0 - dist) * (1.0 - ny * 0.52);
                                }
                            }
                            if beam_str > 0.16 && dr >= 1.0 {
                                let r_col = lerp_rgb(water_rgb, beam_col, clamp(beam_str * 0.72, 0.2, 0.9));
                                let ch = if beam_str > 0.72 {
                                    if (row + col) % 3 == 0 { '/' } else { ':' }
                                } else {
                                    sky_wash_glyph(clamp(0.18 + beam_str * 0.42, 0.12, 0.58), col, row)
                                };
                                if ch != ' ' {
                                    grid.write(col as i64, row as i64, ch, r_col, 97.2);
                                    continue;
                                }
                            }
                            let shimmer = (col as f64 * 0.18 + row as f64 * 0.45 - t * 1.2).sin() * 0.035;
                            let wash_d = clamp(0.24 * (1.0 - ny).powf(0.92) + 0.06 + shimmer, 0.05, 0.3);
                            let ch = sky_wash_glyph(wash_d, col, row);
                            if ch != ' ' {
                                grid.write(col as i64, row as i64, ch, water_rgb, 99.0);
                            }
                        }
                    }

                    // 3-row animated water surface meniscus
                    for col in 1..cols.saturating_sub(1) {
                        let w_off = ((col as f64 * 0.24 + t * 1.85).sin() * 0.55).round() as i64;
                        let sr = (hood_bot as i64 + w_off).clamp(hood_bot as i64, sand_top.saturating_sub(3) as i64);
                        let sparkle = (col + (t * 3.1).floor() as usize) % 4 == 0;
                        let crest_ch = if sparkle { '~' } else if col % 2 == 0 { '-' } else { '=' };
                        grid.write(col as i64, sr, crest_ch, water_line, 92.5);
                        if sr + 1 < sand_top as i64 {
                            let sub_col = lerp_rgb(pal.sky_top, light_bar, 0.3);
                            let sub_ch = if (col + (t * 2.2).floor() as usize) % 3 == 0 { '~' } else { '\'' };
                            grid.write(col as i64, sr + 1, sub_ch, sub_col, 95.0);
                        }
                        if sr + 2 < sand_top as i64 && col > left_col && col < right_col && (col + (t * 1.5).floor() as usize) % 3 == 0 {
                            grid.write(col as i64, sr + 2, '.', pal.sky_top, 96.2);
                        }
                    }

                    // Dual-depth sculpted aquascape hardscape
                    if *rock_silhouette {
                        let glass_w = span_w.max(1.0);
                        for col in (left_col + 1)..right_col {
                            let nx = (col - left_col) as f64 / glass_w;
                            let far_h = (nx * 4.8 + 0.5).sin() * 1.6 + (nx * 10.6 - 0.9).cos() * 0.8 + 2.5;
                            let far_top = (sand_top.saturating_sub((far_h.round() as usize).max(1))).max(hood_bot + 3);
                            let near_l = (-((nx - 0.2) / 0.16).powi(2)).exp() * 4.4;
                            let near_r = (-((nx - 0.8) / 0.18).powi(2)).exp() * 4.9;
                            let slope_sign = if nx < 0.5 { nx - 0.2 } else { nx - 0.8 };
                            let near_h = near_l + near_r + (nx * 14.0).sin() * 0.5;
                            let near_top = if near_h > 1.2 {
                                (sand_top.saturating_sub(near_h.round() as usize)).max(hood_bot + 3)
                            } else {
                                sand_top
                            };
                            for row in far_top..sand_top {
                                if row >= near_top {
                                    let is_crest = row == near_top;
                                    let lit = slope_sign * pal.light_dir[0] < 0.0 || row <= near_top + 1;
                                    let rc = if lit { rock_hi } else { rock_sh };
                                    let ch = if is_crest {
                                        if col % 3 == 0 { '^' } else { '_' }
                                    } else if lit {
                                        if (row + col) % 2 == 0 { ';' } else { ':' }
                                    } else if (row + col) % 2 == 0 {
                                        ','
                                    } else {
                                        '.'
                                    };
                                    grid.write(col as i64, row as i64, ch, rc, 95.6);
                                } else {
                                    let ch = if row == far_top {
                                        if col % 3 == 0 { '^' } else { '~' }
                                    } else if (row + col) % 2 == 0 {
                                        '.'
                                    } else {
                                        ':'
                                    };
                                    grid.write(col as i64, row as i64, ch, rock_far, 96.5);
                                }
                            }
                        }
                    }

                    // Organic 1-point perspective rippled sand bed + shimmering caustic light web
                    let bed_rows = (rows.saturating_sub(sand_top)).max(1) as f64;
                    for row in (sand_top + 1)..rows {
                        let dy = (row - sand_top) as f64;
                        let fy = dy / bed_rows;
                        let persp_expand = 1.0 + dy / ((sand_top as i64 - vp_row).max(2) as f64);
                        let edge_l = (left_col as f64 + (left_col as f64 - vp_col) * (dy / vp_bot_span)).round() as i64;
                        let edge_r = (right_col as f64 + (right_col as f64 - vp_col) * (dy / vp_bot_span)).round() as i64;
                        let c_start = (edge_l + 1).max(0) as usize;
                        let c_end = edge_r.min(cols as i64).max(0) as usize;
                        let unit = ((span_w * 0.5 * persp_expand) / 3.0).max(6.0);
                        let bed_col = lerp_rgb(lerp_rgb(pal.shadow, sand_col, 0.42), sand_col, clamp(fy * 1.15, 0.0, 1.0));
                        for col in c_start..c_end {
                            let u = (col as f64 - vp_col) / unit;
                            let caustic = (col as f64 * 0.26 + row as f64 * 0.62 - t * 1.5).sin()
                                + (col as f64 * 0.17 - row as f64 * 0.46 + t * 1.15).cos();
                            if *caustic_bed && caustic > 1.05 {
                                let cc = lerp_rgb(beam_col, pal.celestial, clamp((caustic - 1.05) * 0.9, 0.0, 1.0));
                                let ch = if caustic > 1.52 { ':' } else if caustic > 1.28 { '\'' } else { '.' };
                                grid.write(col as i64, row as i64, ch, cc, 95.8);
                            } else {
                                let ripple = (u * 3.6 + dy * 0.95).sin();
                                let h = hash_cell(col + 13, row * 3);
                                if ripple > 0.72 {
                                    grid.write(col as i64, row as i64, if (col + dy as usize) % 3 == 0 { '~' } else { '-' }, bed_col, 96.8);
                                } else if h > 0.88 && dy >= 2.0 {
                                    grid.write(col as i64, row as i64, if h > 0.96 { 'o' } else { ',' }, bed_col, 97.2);
                                } else if (col + row * 2) % 3 == 0 {
                                    grid.write(col as i64, row as i64, '.', bed_col, 98.0);
                                }
                            }
                        }
                    }

                    if *glass_sheen {
                        for k in 0..4 {
                            grid.write((left_col + 3 + k) as i64, (hood_bot + 3 + k) as i64, '/', pal.celestial, 97.0);
                            grid.write((right_col.saturating_sub(3 + k)) as i64, (hood_bot + 4 + k) as i64, '/', pal.celestial, 97.0);
                        }
                    }
                }

                BackgroundLayerSpec::Shoreline {
                    foam_glyphs,
                    caustic_bed,
                    bank_slope_rows,
                    ripples,
                } => {
                    let horizon_row = ((horizon_y * rows as f64).round() as usize).max(2);
                    let wet_sand_col = lerp_rgb(pal.ground, pal.accent_far, 0.34);
                    let foam_col = lerp_rgb(pal.celestial, pal.mono_ink, if pal.is_dark { 0.22 } else { 0.06 });
                    let water_shallow = lerp_rgb(pal.sky_top, pal.accent_near, 0.28);
                    let water_deep = lerp_rgb(pal.sky_top, pal.accent_far, 0.56);

                    for col in 0..cols {
                        let nx = col as f64 / (cols.saturating_sub(1)).max(1) as f64;
                        let shore_z = self.space.shore_z_at(nx, t);
                        let shore_row = (self.space.z_to_screen_y(shore_z, rows as f64).round() as usize)
                            .clamp(horizon_row + 3, rows.saturating_sub(5));

                        for row in horizon_row..shore_row {
                            let is_wet = row + *bank_slope_rows >= shore_row;
                            let sc = if is_wet { wet_sand_col } else { pal.ground };
                            let h = hash_cell(col, row);
                            if is_wet {
                                if (col + row) % 3 == 0 || h > 0.72 {
                                    grid.write(col as i64, row as i64, if h > 0.85 { ':' } else { ',' }, sc, 94.2);
                                }
                            } else if row == horizon_row {
                                if col % 4 == 0 {
                                    grid.write(col as i64, row as i64, '-', sc, 95.6);
                                }
                            } else if h > 0.91 {
                                grid.write(col as i64, row as i64, if h > 0.965 { '*' } else { '\'' }, sc, 95.8);
                            } else if h < 0.06 {
                                grid.write(col as i64, row as i64, '.', sc, 96.4);
                            }
                        }

                        let crest_ch = if (col + (t * 3.0).floor() as usize) % 3 == 0 {
                            foam_glyphs[0]
                        } else {
                            foam_glyphs[1]
                        };
                        grid.write(col as i64, shore_row as i64, crest_ch, foam_col, 91.5);
                        if shore_row + 1 < rows && (col + (t * 2.0).floor() as usize) % 2 == 0 {
                            grid.write(col as i64, (shore_row + 1) as i64, '.', water_shallow, 93.2);
                        }

                        let water_span = (rows.saturating_sub(1).saturating_sub(shore_row)).max(2) as f64;
                        for row in (shore_row + 1)..rows {
                            let wt = (row - shore_row) as f64 / water_span;
                            let wc = lerp_rgb(water_shallow, water_deep, wt);
                            let caustic = (col as f64 * 0.28 + row as f64 * 0.65 - t * 1.5).sin()
                                + (col as f64 * 0.19 - row as f64 * 0.45 + t * 1.1).cos();
                            if row >= rows.saturating_sub(2) {
                                if *caustic_bed && caustic > 1.2 {
                                    grid.write(col as i64, row as i64, ':', pal.celestial_glow, 94.5);
                                } else if hash_cell(col + 11, row) > 0.72 {
                                    let pch = if hash_cell(col, row) > 0.93 { 'o' } else { '.' };
                                    grid.write(col as i64, row as i64, pch, pal.ground, 95.2);
                                } else {
                                    grid.write(col as i64, row as i64, '~', pal.ground, 96.2);
                                }
                            } else if *ripples
                                && (row - shore_row) % 3 == 1
                                && (col + row + (t * 2.2).floor() as usize) % 5 == 0
                            {
                                grid.write(col as i64, row as i64, '~', wc, 96.0);
                            } else if (!pal.is_dark || theme == "sunset")
                                && (col + 120 - ((row as f64 * 0.35).round() as usize)) % 14 == 0
                                && row % 2 == 0
                            {
                                grid.write(col as i64, row as i64, '/', pal.celestial_glow, 97.4);
                            } else if (col + row * 3) % 7 == 0 {
                                grid.write(col as i64, row as i64, '.', wc, 97.8);
                            }
                        }
                    }
                }

                BackgroundLayerSpec::Seaweed { strands, color_slot } => {
                    let bot_row = ((rows as f64 * self.space.floor_bottom_y()).round() as usize).min(rows - 1);
                    let col_rgb = resolve_color_slot(&pal, color_slot);
                    for (i, st) in strands.iter().enumerate() {
                        let base_col = (st.x * cols as f64).round() as i64;
                        let h_rows = ((st.height * rows as f64).round() as usize).max(2);
                        let strand_depth = if st.foreground {
                            st.depth.unwrap_or(3.4)
                        } else if let Some(zv) = st.z {
                            depth_for_z(zv) + 2.8
                        } else {
                            st.depth.unwrap_or(91.0)
                        };
                        let strand_col = if st.foreground {
                            lerp_rgb(col_rgb, pal.celestial, 0.14)
                        } else if st.z.is_some_and(|zv| zv < 0.4) {
                            lerp_rgb(col_rgb, pal.sky_mid, 0.34)
                        } else {
                            col_rgb
                        };
                        for dr in 0..h_rows {
                            let row = bot_row as i64 - dr as i64;
                            if row < 1 {
                                break;
                            }
                            let phase = st.phase.unwrap_or(i as f64 * 1.1);
                            let sway = (dr as f64 * 0.52 - t * st.sway_freq + phase).sin();
                            let off = (sway * st.sway_amp * (dr as f64 / h_rows as f64)).round() as i64;
                            let is_leaf = dr > 1 && dr + 1 < h_rows && (dr + i) % 3 == 0 && st.glyphs[0] == '(';
                            let ch = if is_leaf {
                                if sway >= 0.0 { '}' } else { '{' }
                            } else if sway >= 0.0 {
                                st.glyphs[1]
                            } else {
                                st.glyphs[0]
                            };
                            grid.write(base_col + off, row, ch, strand_col, strand_depth);
                        }
                    }
                }

                BackgroundLayerSpec::RoomFrame {
                    wall_bottom_y,
                    floor_pattern,
                    window,
                } => {
                    let wall_bot = ((rows as f64 * wall_bottom_y.unwrap_or(horizon_y)).round() as usize)
                        .clamp(5, rows.saturating_sub(5));
                    let frame_col = pal.mono_muted;
                    let trim_col = pal.mono_mid;
                    let floor_rgb = pal.ground;
                    let pat = floor_pattern.as_str();

                    if pat != "tatami" {
                        for col in 0..cols {
                            grid.write(col as i64, wall_bot as i64, '=', trim_col, 95.0);
                        }
                        let max_r = (rows as f64 * 0.94).floor() as usize;
                        for row in (wall_bot + 1)..max_r {
                            for col in 0..cols {
                                match pat {
                                    "wood" => {
                                        if (row - wall_bot) % 3 == 0 {
                                            grid.write(col as i64, row as i64, '-', floor_rgb, 96.0);
                                        } else if (col + row * 9) % 18 == 0 {
                                            grid.write(col as i64, row as i64, '|', floor_rgb, 96.0);
                                        }
                                    }
                                    "tile" => {
                                        if (row - wall_bot) % 3 == 0 {
                                            grid.write(col as i64, row as i64, if col % 6 == 0 { '+' } else { '-' }, floor_rgb, 96.0);
                                        } else if col % 6 == 0 {
                                            grid.write(col as i64, row as i64, '|', floor_rgb, 96.0);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        if let Some(w) = window {
                            let c0 = ((w.x0 * cols as f64).floor() as usize).max(2);
                            let c1 = ((w.x1 * cols as f64).ceil() as usize).min(cols.saturating_sub(3));
                            let r0 = ((w.y0 * rows as f64).floor() as usize).max(1);
                            let r1 = ((w.y1 * rows as f64).ceil() as usize).min(wall_bot.saturating_sub(1));
                            if c1 > c0 + 1 && r1 > r0 + 1 {
                                let mid_c = (c0 + c1) / 2;
                                let mid_r = (r0 + r1) / 2;
                                if w.show_sky {
                                    for row in (r0 + 1)..r1 {
                                        let ny = (row - r0) as f64 / (r1 - r0).max(1) as f64;
                                        let sky_rgb = sample_sky_row_color(&pal, ny);
                                        for col in (c0 + 1)..c1 {
                                            let nx = (col - c0) as f64 / (c1 - c0).max(1) as f64;
                                            if theme == "night" && hash_cell(col * 3, row * 5) > 0.94 {
                                                grid.write(col as i64, row as i64, '*', pal.celestial, 97.0);
                                            } else if theme != "night"
                                                && ((nx - 0.72) * 1.4).hypot(ny - 0.28) < 0.16
                                            {
                                                grid.write(col as i64, row as i64, 'o', pal.celestial, 97.0);
                                            } else {
                                                let ch = sky_wash_glyph(0.26 + ny * 0.22, col, row);
                                                if ch != ' ' {
                                                    grid.write(col as i64, row as i64, ch, sky_rgb, 98.5);
                                                }
                                            }
                                        }
                                    }
                                }
                                for col in c0..=c1 {
                                    let ch = if col == c0 || col == c1 { '+' } else { '-' };
                                    grid.write(col as i64, r0 as i64, ch, trim_col, 93.0);
                                    grid.write(col as i64, r1 as i64, ch, trim_col, 93.0);
                                    if w.mullions && r1 - r0 >= 5 {
                                        grid.write(col as i64, mid_r as i64, ch, frame_col, 94.0);
                                    }
                                }
                                for row in (r0 + 1)..r1 {
                                    grid.write(c0 as i64, row as i64, '|', trim_col, 93.0);
                                    grid.write(c1 as i64, row as i64, '|', trim_col, 93.0);
                                    if w.mullions && c1 - c0 >= 8 {
                                        grid.write(
                                            mid_c as i64,
                                            row as i64,
                                            if row == mid_r { '+' } else { '|' },
                                            frame_col,
                                            94.0,
                                        );
                                    }
                                }
                            }
                        }
                        continue;
                    }

                    // Rich 1-point perspective Japanese washitsu (tatami room)
                    let ceil_row = ((rows as f64 * 0.09).round() as usize)
                        .min(wall_bot.saturating_sub(5))
                        .max(1);
                    let left_col = ((cols as f64 * 0.08).round() as usize).max(4);
                    let right_col = ((cols as f64 * 0.92).round() as usize).min(cols.saturating_sub(5));
                    let vp_col = cols as f64 * 0.5;
                    let vp_row = (((ceil_row + wall_bot) as f64 * 0.52).round() as usize).max(ceil_row + 1);
                    let warm_theme = theme == "sunset" || theme == "night";
                    let sun_beam_col = lerp_rgb(floor_rgb, pal.mote, if theme == "night" { 0.42 } else { 0.58 });
                    let shoji_paper = lerp_rgb(pal.mono_mid, pal.mote, if warm_theme { 0.48 } else { 0.24 });
                    let wall_base = lerp_rgb(pal.shadow, frame_col, if pal.is_dark { 0.55 } else { 0.72 });
                    let wall_lit = lerp_rgb(wall_base, pal.mote, if warm_theme { 0.34 } else { 0.26 });
                    let ceil_wood = lerp_rgb(pal.shadow, frame_col, 0.65);
                    let tatami_dark = lerp_rgb(pal.shadow, floor_rgb, if pal.is_dark { 0.68 } else { 0.84 });
                    let tatami_light = lerp_rgb(floor_rgb, pal.mote, 0.16);
                    let toko_wash = lerp_rgb(pal.shadow, wall_base, 0.62);

                    // 1. Ceiling (warm perspective wood plank wash, saobuchi ribs & top nageshi lintel)
                    let vp_ceil_span = (vp_row.saturating_sub(ceil_row)).max(1) as f64;
                    for r in 0..ceil_row {
                        let t_ceil = (ceil_row - r) as f64 / vp_ceil_span;
                        let c_edge_l = (left_col as f64 + (left_col as f64 - vp_col) * t_ceil).round() as i64;
                        let c_edge_r = (right_col as f64 + (right_col as f64 - vp_col) * t_ceil).round() as i64;
                        grid.write(c_edge_l, r as i64, '\\', trim_col, 94.0);
                        grid.write(c_edge_r, r as i64, '/', trim_col, 94.0);
                        let c_dens = 0.28 - (r as f64 / ceil_row.max(1) as f64) * 0.1;
                        let col_s = (c_edge_l + 1).max(0) as usize;
                        let col_e = c_edge_r.min(cols as i64).max(0) as usize;
                        for col in col_s..col_e {
                            let ch = sky_wash_glyph(c_dens, col, r);
                            if ch != ' ' {
                                grid.write(col as i64, r as i64, ch, ceil_wood, 98.5);
                            }
                        }
                        for rib_frac in [0.28_f64, 0.5, 0.72] {
                            let bx = left_col as f64 + (right_col.saturating_sub(left_col) as f64) * rib_frac;
                            let rx = (bx + (bx - vp_col) * t_ceil).round() as i64;
                            let sym = if rib_frac < 0.45 {
                                '\\'
                            } else if rib_frac > 0.55 {
                                '/'
                            } else {
                                '|'
                            };
                            grid.write(rx, r as i64, sym, trim_col, 95.5);
                        }
                    }
                    for col in left_col..=right_col.min(cols.saturating_sub(1)) {
                        let ch = if col == left_col || col == right_col { '+' } else { '=' };
                        grid.write(col as i64, ceil_row as i64, ch, trim_col, 93.8);
                    }

                    // 2. Corner hashira posts & ambient-lit juraku plaster wall + side dado walls
                    let mut win_c0 = ((window.as_ref().map(|w| w.x0).unwrap_or(0.34) * cols as f64).floor() as usize)
                        .max(left_col + 3);
                    let mut win_c1 = ((window.as_ref().map(|w| w.x1).unwrap_or(0.86) * cols as f64).ceil() as usize)
                        .min(right_col.saturating_sub(2));
                    if win_c1 < win_c0 + 16 {
                        win_c0 = ((cols as f64 * 0.25).floor() as usize).max(left_col + 2);
                        win_c1 = ((cols as f64 * 0.85).ceil() as usize).min(right_col.saturating_sub(2));
                    }
                    let win_mid_c = (win_c0 + win_c1) as f64 * 0.5;
                    let wain_row = ceil_row + ((wall_bot.saturating_sub(ceil_row) as f64) * 0.42).round() as usize;
                    for row in (ceil_row + 1)..wall_bot {
                        grid.write(left_col as i64, row as i64, '|', trim_col, 93.5);
                        grid.write(right_col as i64, row as i64, '|', trim_col, 93.5);
                        let y_frac = (row - ceil_row) as f64 / wall_bot.saturating_sub(ceil_row).max(1) as f64;
                        for col in (left_col + 1)..right_col {
                            let dist_win = (col as f64 - win_mid_c).abs() / (cols as f64 * 0.5).max(1.0);
                            let mut warmth = clamp(1.0 - dist_win * 1.15, 0.0, 1.0) * (0.45 + 0.3 * y_frac);
                            if warm_theme {
                                let dl = ((col as f64 / cols as f64 - 0.865) * 2.2)
                                    .hypot((row as f64 / rows as f64 - 0.44) * 3.0);
                                warmth = warmth.max(clamp(1.0 - dl * 2.1, 0.0, 1.0));
                            }
                            let wc = lerp_rgb(wall_base, wall_lit, warmth);
                            let ch = sky_wash_glyph(0.14 + warmth * 0.18 + y_frac * 0.06, col, row);
                            if ch != ' ' {
                                grid.write(col as i64, row as i64, ch, wc, 98.8);
                            }
                        }
                        for col in 0..cols {
                            if col >= left_col && col <= right_col {
                                continue;
                            }
                            if row == wain_row {
                                grid.write(col as i64, row as i64, '-', trim_col, 95.0);
                            } else if row > wain_row {
                                if (col + row * 2) % 4 == 0 {
                                    grid.write(
                                        col as i64,
                                        row as i64,
                                        if col < left_col { '\\' } else { '/' },
                                        ceil_wood,
                                        98.2,
                                    );
                                }
                            } else {
                                let sch = sky_wash_glyph(0.18, col, row);
                                if sch != ' ' {
                                    grid.write(col as i64, row as i64, sch, wall_base, 98.6);
                                }
                            }
                        }
                    }

                    for col in left_col..=right_col.min(cols.saturating_sub(1)) {
                        let ch = if col == left_col || col == right_col { '+' } else { '=' };
                        grid.write(col as i64, wall_bot as i64, ch, trim_col, 94.0);
                    }

                    // 3. Shoji yukimi window with glowing kumiko screens & mini-outdoor garden view
                    let mut open_l = win_c0 + 4;
                    let mut open_r = win_c1.saturating_sub(4);
                    if let Some(w) = window {
                        if win_c1 > win_c0 + 8 {
                            let r0 = ((w.y0 * rows as f64).floor() as usize).max(ceil_row + 1);
                            let r1 = ((w.y1 * rows as f64).ceil() as usize).min(wall_bot.saturating_sub(1));
                            let shoji_w = ((((win_c1 - win_c0) as f64) * 0.2).floor() as usize).clamp(3, 9);
                            open_l = win_c0 + shoji_w;
                            open_r = win_c1.saturating_sub(shoji_w);
                            let shoji_split_r = r0 + ((((r1.saturating_sub(r0)) as f64) * 0.65).floor() as usize).max(2);
                            let carve_win_clouds = (theme == "day" || theme == "morning") && self.weather.kind == WKind::Clear;
                            let cloud_ramp_w = [
                                pal.cloud_shade,
                                lerp_rgb(pal.cloud_shade, pal.cloud_light, 0.35),
                                lerp_rgb(pal.cloud_shade, pal.cloud_light, 0.7),
                                pal.cloud_light,
                            ];

                            if w.show_sky && r1 > r0 + 1 {
                                let c_thr = match theme {
                                    "day" => 0.48,
                                    "sunset" => 0.54,
                                    _ => 0.64,
                                };
                                for row in (r0 + 1)..r1 {
                                    let ny = (row - r0) as f64 / (r1 - r0).max(1) as f64;
                                    let sky_rgb = sample_sky_row_color(&pal, ny);
                                    for col in (win_c0 + 1)..win_c1 {
                                        let in_left_shoji = col < open_l && row < shoji_split_r;
                                        let in_right_shoji = col > open_r && row < shoji_split_r;
                                        if in_left_shoji || in_right_shoji {
                                            let local_c = if in_left_shoji { col - win_c0 } else { win_c1 - col };
                                            let local_r = row - r0;
                                            let is_grid_r = local_r % 2 == 0;
                                            let is_grid_c = local_c % 3 == 0;
                                            if is_grid_r && is_grid_c {
                                                grid.write(col as i64, row as i64, '+', frame_col, 94.5);
                                            } else if is_grid_r {
                                                grid.write(col as i64, row as i64, '-', frame_col, 94.8);
                                            } else if is_grid_c {
                                                grid.write(col as i64, row as i64, '|', frame_col, 94.8);
                                            } else {
                                                let pg = lerp_rgb(shoji_paper, pal.celestial_glow, ny * 0.22 + if warm_theme { 0.14 } else { 0.04 });
                                                grid.write(col as i64, row as i64, if (col + row) % 2 == 0 { ':' } else { '.' }, pg, 96.2);
                                            }
                                            continue;
                                        }

                                        let nx = (col as f64 - open_l as f64) / (open_r.saturating_sub(open_l).max(1) as f64);
                                        let far_ridge = r1 as i64 - 2 - (1.4 + (nx * 4.4 + 0.4).sin() * 1.1).round() as i64;
                                        let near_ridge = r1 as i64 - 1 - (0.8 + (nx * 7.2 - 0.5).cos() * 0.7).round() as i64;
                                        let sway = (t * 1.1 + row as f64 * 0.55).sin() * 0.45;
                                        let b_sway = sway.round() as i64;
                                        let ci = col as i64;
                                        let is_bamboo = open_r > open_l + 9
                                            && row + 4 >= r1
                                            && (ci == open_l as i64 + 3 + b_sway
                                                || ci == open_r as i64 - 2 + b_sway
                                                || ci == open_r as i64 - 5 + b_sway);
                                        if row + 1 == r1 && (col.saturating_sub(open_l)) % 4 == 0 {
                                            grid.write(ci, row as i64, '=', trim_col, 94.6);
                                        } else if is_bamboo {
                                            let leaf = row + 4 == r1 || ((row + col) % 3 == 0 && ci == open_r as i64 - 5 + b_sway);
                                            grid.write(ci, row as i64, if leaf { '/' } else { '|' }, pal.accent_near, 95.2);
                                        } else if (row as i64) >= near_ridge {
                                            grid.write(ci, row as i64, if row as i64 == near_ridge { '^' } else { ':' }, pal.accent_near, 95.8);
                                        } else if (row as i64) >= far_ridge {
                                            grid.write(ci, row as i64, if row as i64 == far_ridge { '~' } else { '.' }, pal.accent_far, 96.4);
                                        } else {
                                            let raw_c = cloud_density(nx * 0.65, ny * 1.1, t, 1.5);
                                            if raw_c > c_thr {
                                                let str_v = clamp((raw_c - c_thr) / (1.0 - c_thr), 0.0, 1.0);
                                                let c_ch = glyph_for(str_v * if carve_win_clouds { 0.44 } else { 0.62 }, col, row);
                                                if c_ch != ' ' {
                                                    let cc = cloud_ramp_w[(str_v * 3.0).round().clamp(0.0, 3.0) as usize];
                                                    grid.write(ci, row as i64, c_ch, cc, 97.0);
                                                    continue;
                                                }
                                            }
                                            let d_cel = ((nx - 0.72) * 1.4).hypot(ny - 0.27);
                                            if theme != "night" && d_cel < 0.24 {
                                                let core = d_cel < 0.13;
                                                let ch = if core {
                                                    if d_cel < 0.06 { '@' } else { 'o' }
                                                } else {
                                                    ':'
                                                };
                                                grid.write(
                                                    ci,
                                                    row as i64,
                                                    ch,
                                                    if core { pal.celestial } else { pal.celestial_glow },
                                                    if core { 96.0 } else { 97.4 },
                                                );
                                            } else if theme == "night" && d_cel < 0.15 {
                                                grid.write(ci, row as i64, if d_cel < 0.09 { ')' } else { '.' }, pal.celestial, 96.2);
                                            } else if theme == "night" && hash_cell(col * 3, row * 5) > 0.91 {
                                                grid.write(ci, row as i64, '*', pal.celestial, 97.0);
                                            } else {
                                                let ch = sky_wash_glyph(0.28 + ny * 0.22, col, row);
                                                if ch != ' ' {
                                                    grid.write(ci, row as i64, ch, sky_rgb, 98.5);
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            for col in win_c0..=win_c1 {
                                let edge_ch = if col == win_c0 || col == win_c1 { '+' } else { '=' };
                                grid.write(col as i64, r0 as i64, edge_ch, trim_col, 93.0);
                                grid.write(col as i64, r1 as i64, edge_ch, trim_col, 93.0);
                                if col <= open_l || col >= open_r {
                                    let bar_ch = if col == win_c0 || col == open_l || col == open_r || col == win_c1 {
                                        '+'
                                    } else {
                                        '-'
                                    };
                                    grid.write(col as i64, shoji_split_r as i64, bar_ch, trim_col, 93.5);
                                }
                            }
                            for row in (r0 + 1)..r1 {
                                grid.write(win_c0 as i64, row as i64, '|', trim_col, 93.0);
                                grid.write(win_c1 as i64, row as i64, '|', trim_col, 93.0);
                                grid.write(open_l as i64, row as i64, '|', trim_col, 93.5);
                                grid.write(open_r as i64, row as i64, '|', trim_col, 93.5);
                            }
                        }
                    }

                    // 4. Recessed tokonoma alcove (wash, plinth, ink scroll, flower vase)
                    let toko_l = left_col + 2;
                    let toko_r = win_c0.saturating_sub(2);
                    if toko_r >= toko_l + 11 && wall_bot >= ceil_row + 7 {
                        let toko_w = toko_r - toko_l + 1;
                        let toko_top = ceil_row + 1;
                        let toko_bot = wall_bot - 1;
                        for col in toko_l..=toko_r {
                            grid.write(col as i64, toko_top as i64, if col == toko_r { '+' } else { '-' }, trim_col, 93.5);
                            grid.write(col as i64, toko_bot as i64, if col == toko_r { '+' } else { '=' }, trim_col, 93.5);
                        }
                        for row in (toko_top + 1)..toko_bot {
                            grid.write(toko_r as i64, row as i64, '|', trim_col, 93.5);
                            for col in toko_l..toko_r {
                                let rch = sky_wash_glyph(0.24, col, row);
                                if rch != ' ' {
                                    grid.write(col as i64, row as i64, rch, toko_wash, 98.0);
                                }
                            }
                        }
                        let s_mid = (toko_l + toko_r - 1) / 2;
                        let s_half = ((((toko_w.saturating_sub(4)) as f64) * 0.35).floor() as usize).clamp(2, 4);
                        let sc_l = s_mid.saturating_sub(s_half);
                        let sc_r = s_mid + s_half;
                        let sc_top = toko_top + 1;
                        let sc_bot = (toko_bot.saturating_sub(2)).max(sc_top + 3);
                        for col in sc_l..=sc_r {
                            let edge = col == sc_l || col == sc_r;
                            grid.write(col as i64, sc_top as i64, if edge { 'o' } else { '-' }, trim_col, 94.2);
                            grid.write(col as i64, sc_bot as i64, if edge { 'o' } else { '=' }, trim_col, 94.2);
                        }
                        for row in (sc_top + 1)..sc_bot {
                            grid.write(sc_l as i64, row as i64, '|', frame_col, 94.5);
                            grid.write(sc_r as i64, row as i64, '|', frame_col, 94.5);
                            if row == sc_top + 1 && s_mid >= sc_l + 2 {
                                grid.write((s_mid - 1) as i64, row as i64, '/', pal.mono_ink, 94.8);
                                grid.write(s_mid as i64, row as i64, '^', pal.mono_ink, 94.8);
                                grid.write((s_mid + 1) as i64, row as i64, '\\', pal.mono_ink, 94.8);
                            } else if row == sc_top + 2 && s_mid >= sc_l + 2 {
                                grid.write(s_mid as i64, row as i64, '~', frame_col, 94.8);
                                if sc_r >= s_mid + 2 {
                                    grid.write((s_mid + 1) as i64, row as i64, 'o', pal.mono_accent, 94.8);
                                }
                            }
                        }
                        let vase_c = (sc_r + 2).min(toko_r.saturating_sub(3));
                        if vase_c + 1 < toko_r {
                            grid.write(vase_c as i64, (toko_bot - 1) as i64, '(', pal.mono_accent, 94.0);
                            grid.write((vase_c + 1) as i64, (toko_bot - 1) as i64, ')', pal.mono_accent, 94.0);
                            if toko_bot >= toko_top + 3 {
                                grid.write(vase_c as i64, (toko_bot - 2) as i64, '*', pal.accent_near, 94.0);
                                grid.write((vase_c + 1) as i64, (toko_bot - 2) as i64, '/', pal.accent_near, 94.0);
                            }
                        }
                    }

                    // 5. Woven 1-pt perspective tatami floor + mullioned sun/moon light pool & andon glow
                    let max_floor_row = (rows as f64 * 0.96).floor() as usize;
                    let floor_h = max_floor_row.saturating_sub(wall_bot).max(3);
                    let band_norms = [0.16_f64, 0.37, 0.64];
                    let seam_rows: [usize; 3] = [
                        wall_bot + ((band_norms[0].powf(1.32) * floor_h as f64).round() as usize).max(1),
                        wall_bot + ((band_norms[1].powf(1.32) * floor_h as f64).round() as usize).max(1),
                        wall_bot + ((band_norms[2].powf(1.32) * floor_h as f64).round() as usize).max(1),
                    ];
                    let back_half_w = ((right_col.saturating_sub(left_col) as f64) * 0.5).max(12.0);
                    let light_tilt_x = clamp(-pal.light_dir[0] * 0.9, -0.6, 0.6);
                    let vp_floor_span = (wall_bot.saturating_sub(vp_row)).max(1) as f64;
                    let beam_span_l = open_l as f64;
                    let beam_span_r = open_r as f64;
                    let mid_mullion_col = ((open_l + open_r) as f64) * 0.5;

                    for row in (wall_bot + 1)..max_floor_row {
                        let dy_row = (row - wall_bot) as f64;
                        let persp_expand = 1.0 + dy_row / (wall_bot.saturating_sub(vp_row).max(2) as f64);
                        let wall_edge_l = (left_col as f64 + (left_col as f64 - vp_col) * (dy_row / vp_floor_span)).round() as i64;
                        let wall_edge_r = (right_col as f64 + (right_col as f64 - vp_col) * (dy_row / vp_floor_span)).round() as i64;
                        let is_horiz_seam = seam_rows.contains(&row);
                        let band_idx = seam_rows.iter().filter(|&&sr| row > sr).count();

                        let floor_frac = dy_row / floor_h as f64;
                        let mat_tone = lerp_rgb(tatami_dark, tatami_light, clamp(floor_frac * 0.85, 0.0, 1.0));
                        let beam_shift = light_tilt_x * floor_frac * cols as f64 * 0.16;
                        let beam_min = beam_span_l + beam_shift - floor_frac * 3.0;
                        let beam_max = beam_span_r + beam_shift + floor_frac * 5.0;
                        let in_beam_depth = floor_frac > 0.03 && floor_frac < 0.78;

                        for col in 0..cols {
                            let ci = col as i64;
                            if ci == wall_edge_l && wall_edge_l >= 0 {
                                grid.write(ci, row as i64, '/', trim_col, 94.5);
                                continue;
                            }
                            if ci == wall_edge_r && wall_edge_r < cols as i64 {
                                grid.write(ci, row as i64, '\\', trim_col, 94.5);
                                continue;
                            }
                            if ci < wall_edge_l || ci > wall_edge_r {
                                let sw_ch = sky_wash_glyph(0.16, col, row);
                                if sw_ch != ' ' {
                                    grid.write(ci, row as i64, sw_ch, wall_base, 98.5);
                                }
                                continue;
                            }

                            let half_mat_unit = (back_half_w * persp_expand) / 2.2;
                            let u = (col as f64 - vp_col) / half_mat_unit.max(6.0);
                            let stagger = if band_idx % 2 == 0 { 0.0 } else { 0.5 };
                            let u_shift = u + stagger;
                            let seam_dist = (u_shift - u_shift.round()).abs();
                            let is_vert_seam = seam_dist * half_mat_unit < 0.52;

                            if is_horiz_seam {
                                grid.write(ci, row as i64, if is_vert_seam { '+' } else { '-' }, frame_col, 95.6);
                                continue;
                            }
                            if is_vert_seam {
                                let diag_ch = if (col as f64) < vp_col - 2.0 {
                                    '/'
                                } else if (col as f64) > vp_col + 2.0 {
                                    '\\'
                                } else {
                                    '|'
                                };
                                grid.write(ci, row as i64, diag_ch, frame_col, 95.6);
                                continue;
                            }

                            let beam_center = (beam_min + beam_max) * 0.5;
                            let beam_half = ((beam_max - beam_min) * 0.5).max(1.0);
                            let mullion_gap = (col as f64 - (mid_mullion_col + beam_shift)).abs() < 0.9;
                            let beam_fade = if in_beam_depth && theme != "light" && !mullion_gap {
                                clamp(1.0 - (col as f64 - beam_center).abs() / beam_half, 0.0, 1.0)
                            } else {
                                0.0
                            };
                            let lantern_glow = if warm_theme {
                                let d_lan = ((col as f64 / cols as f64 - 0.865) * 3.0)
                                    .hypot((row as f64 / rows as f64 - 0.52) * 3.6);
                                clamp(1.0 - d_lan * 2.1, 0.0, 1.0)
                            } else {
                                0.0
                            };
                            let light_boost = beam_fade.max(lantern_glow * 0.8);

                            if light_boost > 0.14 {
                                let lc = lerp_rgb(sun_beam_col, pal.celestial, light_boost * 0.35);
                                let l_ch = sky_wash_glyph(0.14 + light_boost * 0.2, col, row);
                                if l_ch != ' ' {
                                    grid.write(ci, row as i64, l_ch, lc, 96.6);
                                    continue;
                                }
                            }

                            let mat_tile = u_shift.floor() as i64 + band_idx as i64;
                            let weave_hit = if mat_tile.rem_euclid(2) == 0 {
                                col % 2 == 0 && (row + col) % 3 != 0
                            } else {
                                row % 2 == 0 && col % 3 != 0
                            };
                            if weave_hit && hash_cell(col + 5, row * 2) > 0.48 {
                                let w_ch = if mat_tile.rem_euclid(2) == 0 { ':' } else { '\'' };
                                grid.write(ci, row as i64, w_ch, mat_tone, 97.6);
                            }
                        }
                    }
                }

                BackgroundLayerSpec::GroundScatter {
                    density_far,
                    density_near,
                    glyphs,
                    accent_glyph,
                    accent_chance,
                    color_slot,
                } => {
                    let gc = resolve_color_slot(&pal, color_slot);
                    for sp in &self.specks {
                        let col = (sp.x * cols as f64).floor() as i64;
                        let row = ((horizon_y + sp.z * (0.88 - horizon_y)) * rows as f64).floor() as i64;
                        let ch = if self.weather.kind == WKind::Snow {
                            if sp.ch == '.' { '*' } else { '.' }
                        } else {
                            sp.ch
                        };
                        let col_rgb = if self.weather.kind == WKind::Snow && pal.is_dark {
                            pal.celestial
                        } else {
                            gc
                        };
                        grid.write(col, row, ch, col_rgb, 96.0);
                    }
                    let cover = if self.weather.kind == WKind::Snow { 0.45 } else { 1.0 };
                    let last_row = (rows as f64 * 0.9).floor() as usize;
                    for row in (horizon_row + 1)..last_row {
                        let ny = (row as f64 / rows as f64 - horizon_y) / (0.9 - horizon_y).max(0.05);
                        if ny <= 0.0 {
                            continue;
                        }
                        let density = (density_far + ny.powf(1.25) * density_near) * cover;
                        for col in 0..cols {
                            if hash_cell(col, row) > density {
                                continue;
                            }
                            let r = hash_cell(col + 37, row + 19);
                            let (ch, tint) = if r > 1.0 - accent_chance {
                                (*accent_glyph, pal.mono_mid)
                            } else {
                                let gi = ((r * glyphs.len() as f64).floor() as usize).min(glyphs.len() - 1);
                                (glyphs[gi], gc)
                            };
                            grid.write(col as i64, row as i64, ch, tint, 96.0);
                        }
                    }
                }

                BackgroundLayerSpec::HorizonLine {
                    glyph,
                    step,
                    color_slot,
                } => {
                    let lc = resolve_color_slot(&pal, color_slot);
                    for col in (1..cols.saturating_sub(1)).step_by((*step).max(1)) {
                        grid.write(col as i64, horizon_row as i64, *glyph, lc, 96.5);
                    }
                }

                BackgroundLayerSpec::Motes {
                    count,
                    glyphs,
                    themes,
                    y_range,
                    drift,
                    speed,
                    color_slot,
                } => {
                    let allowed = themes
                        .as_ref()
                        .is_none_or(|ts| ts.iter().any(|x| x == theme));
                    if !allowed {
                        continue;
                    }
                    if drift == "firefly" && self.weather.kind == WKind::Rain {
                        continue;
                    }
                    let mc = resolve_color_slot(&pal, color_slot);
                    let limit = (*count).min(self.fireflies.len());
                    let span = (y_range[1] - y_range[0]).max(0.1);
                    for ff in self.fireflies.iter().take(limit) {
                        let (fx, fy, intensity) = match drift.as_str() {
                            "bubble" => (
                                ff.x + (t * 1.4 * ff.speed + ff.phase).sin() * 0.018,
                                y_range[1] - ((ff.y + t * 0.14 * speed * ff.speed) % span),
                                1.0,
                            ),
                            "dust" | "petal" => (
                                (ff.x + t * 0.03 * speed * ff.speed) % 1.0,
                                y_range[0] + ((ff.y + t * 0.02 * speed) % span),
                                0.65 + 0.35 * (t + ff.phase).sin(),
                            ),
                            _ => {
                                let pulse = 0.5 + 0.5 * (t * 1.15 * ff.speed + ff.phase).sin();
                                if pulse < 0.35 {
                                    continue;
                                }
                                (
                                    ff.x + (t * 0.26 * ff.speed + ff.phase).sin() * 0.032,
                                    y_range[0]
                                        + (ff.y % span)
                                        + (t * 0.34 * ff.speed + ff.phase).cos() * 0.018,
                                    pulse,
                                )
                            }
                        };
                        let col = (fx * cols as f64).round() as i64;
                        let row = (fy * rows as f64).round() as i64;
                        let ch = if intensity > 0.76 {
                            glyphs[0]
                        } else {
                            glyphs[(glyphs.len() - 1).min(1)]
                        };
                        grid.write(
                            col,
                            row,
                            ch,
                            (
                                (mc.0 as f64 * intensity).round() as u8,
                                (mc.1 as f64 * intensity).round() as u8,
                                (mc.2 as f64 * intensity).round() as u8,
                            ),
                            90.0,
                        );
                    }
                }

                BackgroundLayerSpec::Precipitation => {
                    let snow_fresh = if pal.is_dark { pal.celestial } else { pal.mono_mid };
                    let snow_melt = if pal.is_dark { pal.celestial_glow } else { pal.mono_muted };
                    for p in &self.snow_patches {
                        let col = (p.x * cols as f64).floor() as i64;
                        let row = ((horizon_y + p.z * (0.9 - horizon_y)) * rows as f64).floor() as i64;
                        if p.age < p.hold_dur {
                            grid.write(col, row, p.ch, snow_fresh, 91.0);
                        } else {
                            let mt = (p.age - p.hold_dur) / p.melt_dur.max(0.01);
                            let ch = if mt < 0.35 { ':' } else if mt < 0.72 { '.' } else { '\'' };
                            grid.write(col, row, ch, snow_melt, 92.0);
                        }
                    }
                    let rip_col = if pal.is_dark { pal.celestial_glow } else { pal.cloud_shade };
                    for r in &self.rain_ripples {
                        let rt = r.age / r.max_age.max(0.01);
                        let col = (r.x * cols as f64).floor() as i64;
                        let row = ((horizon_y + r.z * (0.88 - horizon_y)) * rows as f64).floor() as i64;
                        let ch = if rt < 0.3 { '.' } else if rt < 0.68 { 'o' } else { '~' };
                        grid.write(col, row, ch, rip_col, 89.0);
                    }
                    match self.weather.kind {
                        WKind::Rain => {
                            let drop_count = ((cols as f64 * 0.14).round() as usize).max(10);
                            for i in 0..drop_count {
                                let seed = (i as u32).wrapping_mul(2_654_435_761);
                                let spd = 0.3 + ((seed & 63) as f64 / 63.0) * 0.18;
                                let x0 = ((seed >> 6) & 1023) as f64 / 1024.0;
                                let y0 = ((seed >> 16) & 1023) as f64 / 1024.0;
                                let fall = (y0 + t * spd) % 1.0;
                                let col = (((x0 - fall * 0.06 + 1.0) % 1.0) * cols as f64).floor() as i64;
                                let row = (fall * rows as f64).floor() as i64;
                                let front = i % 5 == 0;
                                grid.write(
                                    col,
                                    row,
                                    if front { '/' } else { '\'' },
                                    rip_col,
                                    if front { 4.0 } else { 88.0 },
                                );
                            }
                        }
                        WKind::Snow => {
                            let snow_col = if pal.is_dark { pal.celestial } else { pal.mono_mid };
                            let flake_count = ((cols as f64 * 0.24).round() as usize).max(16);
                            for i in 0..flake_count {
                                let seed = (i as u32).wrapping_mul(1_597_334_677);
                                let spd = 0.065 + ((seed & 63) as f64 / 63.0) * 0.05;
                                let x0 = ((seed >> 6) & 1023) as f64 / 1024.0;
                                let y0 = ((seed >> 16) & 1023) as f64 / 1024.0;
                                let phase = ((seed >> 24) & 255) as f64 / 40.0;
                                let fall = (y0 + t * spd) % 1.0;
                                let sway = (t * 0.65 + phase).sin() * 0.026;
                                let col = (((x0 + sway + 1.0) % 1.0) * cols as f64).floor() as i64;
                                let row = (fall * rows as f64).floor() as i64;
                                let front = i % 4 == 0;
                                let ch = if front { '*' } else if i % 3 == 0 { '+' } else { '.' };
                                grid.write(
                                    col,
                                    row,
                                    ch,
                                    snow_col,
                                    if front { 4.0 } else { 88.0 },
                                );
                            }
                        }
                        _ => {}
                    }
                }

                BackgroundLayerSpec::AsciiProps { items } => {
                    for item in items {
                        if let Some(ts) = &item.themes {
                            if !ts.iter().any(|x| x == theme) {
                                continue;
                            }
                        }
                        let pc = resolve_color_slot(&pal, &item.color_slot);
                        let h = item.lines.len();
                        let max_w = item.lines.iter().map(|s| s.chars().count()).max().unwrap_or(0);
                        let base_col = (item.x * cols as f64 - max_w as f64 * 0.5).round() as i64;
                        let raw_row = (item.y * rows as f64).round() as i64;
                        let top_row = match item.anchor.as_str() {
                            "top" => raw_row,
                            "center" => raw_row - (h as i64) / 2,
                            _ => raw_row - h as i64,
                        };
                        for (r, line) in item.lines.iter().enumerate() {
                            for (c, ch) in line.chars().enumerate() {
                                if ch != ' ' {
                                    grid.write(base_col + c as i64, top_row + r as i64, ch, pc, item.depth);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
