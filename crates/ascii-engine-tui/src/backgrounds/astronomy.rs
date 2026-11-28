use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::math::clamp;

const DEG: f64 = std::f64::consts::PI / 180.0;
const SYNODIC: f64 = 29.530588853;

fn norm_deg(d: f64) -> f64 {
    let m = d % 360.0;
    if m < 0.0 {
        m + 360.0
    } else {
        m
    }
}

fn to_jd(epoch_ms: f64) -> f64 {
    epoch_ms / 86_400_000.0 + 2_440_587.5
}

fn eq_to_hor(ra: f64, dec: f64, jd: f64, lat: f64, lon: f64) -> (f64, f64) {
    let d = jd - 2_451_545.0;
    let gmst = norm_deg(280.460_618_37 + 360.985_647_366_29 * d);
    let lst = norm_deg(gmst + lon) * DEG;
    let ha = lst - ra;
    let sin_lat = lat.sin();
    let cos_lat = lat.cos();
    let sin_dec = dec.sin();
    let cos_dec = dec.cos();
    let cos_ha = ha.cos();
    let sin_ha = ha.sin();
    let sin_alt = clamp(sin_lat * sin_dec + cos_lat * cos_dec * cos_ha, -1.0, 1.0);
    let alt = sin_alt.asin() / DEG;
    let az_south = (sin_ha).atan2(cos_ha * sin_lat - dec.tan() * cos_lat);
    (alt, norm_deg(az_south / DEG + 180.0))
}

#[derive(Clone, Copy)]
pub struct Body {
    pub alt: f64,
    pub x: f64,
    pub y: f64,
    pub visible: bool,
}

fn project(alt: f64, az: f64) -> Body {
    let mut ds = az - 180.0;
    if ds > 180.0 {
        ds -= 360.0;
    }
    if ds < -180.0 {
        ds += 360.0;
    }
    let x = clamp(0.5 + (ds / 115.0) * 0.44, -0.1, 1.1);
    let norm = alt / 76.0;
    let y = if alt >= 0.0 {
        0.96 - clamp(norm, 0.0, 1.15).powf(0.78) * 0.84
    } else {
        0.96 - (alt / 20.0) * 0.35
    };
    Body {
        alt,
        x,
        y,
        visible: alt > -5.5 && (-0.04..=1.04).contains(&x),
    }
}

pub struct Astro {
    pub sun: Body,
    pub moon: Body,
    pub moon_phase: f64,
    pub moon_illum: f64,
    pub night: f64,
    pub theme: &'static str,
    pub light_dir: [f64; 3],
    pub local_hour: usize,
}

pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as f64
}

pub fn apply_time(mut ms: f64, time: &str, tz: f64) -> f64 {
    let parts: Vec<&str> = time.split(':').collect();
    if parts.len() != 2 {
        return ms;
    }
    let (Ok(h), Ok(m)) = (parts[0].parse::<i64>(), parts[1].parse::<i64>()) else {
        return ms;
    };
    let target = (h * 60 + m) as f64;
    let current = (ms / 60_000.0 + tz).rem_euclid(1440.0);
    let mut delta = target - current;
    if delta > 720.0 {
        delta -= 1440.0;
    }
    if delta < -720.0 {
        delta += 1440.0;
    }
    ms += delta * 60_000.0;
    ms
}

pub fn compute_astro(epoch_ms: f64, lat_deg: f64, lon_deg: f64, tz_min: f64) -> Astro {
    let jd = to_jd(epoch_ms);
    let d = jd - 2_451_545.0;
    let t = d / 36_525.0;
    let lat = lat_deg * DEG;
    let eps = (23.439_291 - 0.013_004_2 * t) * DEG;

    let l0 = norm_deg(280.466_46 + 36_000.769_83 * t);
    let m = norm_deg(357.529_11 + 35_999.050_29 * t) * DEG;
    let c = (1.914_602 - 0.004_817 * t) * m.sin()
        + 0.019_993 * (2.0 * m).sin()
        + 0.000_289 * (3.0 * m).sin();
    let sun_lon = norm_deg(l0 + c) * DEG;
    let sun_ra = (eps.cos() * sun_lon.sin()).atan2(sun_lon.cos());
    let sun_dec = (eps.sin() * sun_lon.sin()).asin();
    let (sun_alt, sun_az) = eq_to_hor(sun_ra, sun_dec, jd, lat, lon_deg);
    let refract = if (-2.0..15.0).contains(&sun_alt) {
        0.56 / ((sun_alt + 7.31 / (sun_alt + 4.4)) * DEG).tan() / 60.0
    } else {
        0.0
    };
    let sun = project(sun_alt + refract, sun_az);

    let moon_l = norm_deg(218.316_447_7 + 13.176_396_48 * d);
    let moon_d = norm_deg(297.850_192_1 + 12.190_749_12 * d) * DEG;
    let moon_m = norm_deg(134.963_396_4 + 13.064_992_95 * d) * DEG;
    let moon_f = norm_deg(93.272_095 + 13.229_350_24 * d) * DEG;
    let moon_lon_deg = moon_l
        + 6.288_774 * moon_m.sin()
        + 1.274_027 * (2.0 * moon_d - moon_m).sin()
        + 0.658_314 * (2.0 * moon_d).sin()
        + 0.213_618 * (2.0 * moon_m).sin()
        - 0.185_116 * m.sin()
        - 0.114_332 * (2.0 * moon_f).sin();
    let moon_lat_deg = 5.128_122 * moon_f.sin()
        + 0.280_602 * (moon_m + moon_f).sin()
        + 0.277_693 * (moon_m - moon_f).sin()
        + 0.173_237 * (2.0 * moon_d - moon_f).sin();
    let mlon = norm_deg(moon_lon_deg) * DEG;
    let mlat = moon_lat_deg * DEG;
    let moon_ra = (mlon.sin() * eps.cos() - mlat.tan() * eps.sin()).atan2(mlon.cos());
    let moon_dec = (mlat.sin() * eps.cos() + mlat.cos() * eps.sin() * mlon.sin()).asin();
    let (moon_alt0, moon_az) = eq_to_hor(moon_ra, moon_dec, jd, lat, lon_deg);
    let moon_alt = moon_alt0 - 0.95 * (moon_alt0 * DEG).cos();
    let moon = project(moon_alt, moon_az);

    let elong = norm_deg(moon_lon_deg - (l0 + c));
    let moon_phase = elong / 360.0;
    let _moon_age = moon_phase * SYNODIC;
    let moon_illum = (1.0 - (elong * DEG).cos()) * 0.5;

    let theme = if sun.alt < -5.5 {
        "night"
    } else if sun.alt < 13.0 {
        if sun_az < 180.0 {
            "morning"
        } else {
            "sunset"
        }
    } else {
        "day"
    };
    let night = clamp((-sun.alt - 1.0) / 9.0, 0.0, 1.0);

    let light_dir = {
        let body = if sun.alt > -4.0 {
            Some(&sun)
        } else if moon.alt > 0.0 {
            Some(&moon)
        } else {
            None
        };
        match body {
            Some(b) => {
                let horiz = ((b.x - 0.5) * 1.9).clamp(-0.88, 0.88);
                let elev = (b.alt / 65.0).clamp(0.14, 0.92);
                let forward = 0.48;
                let len = (horiz * horiz + elev * elev + forward * forward).sqrt();
                [horiz / len, elev / len, forward / len]
            }
            None => [-0.34, 0.72, 0.6],
        }
    };

    let local_min = (epoch_ms / 60_000.0 + tz_min).rem_euclid(1440.0);
    let local_hour = ((local_min / 60.0).floor() as usize).min(23);

    Astro {
        sun,
        moon,
        moon_phase,
        moon_illum,
        night,
        theme,
        light_dir,
        local_hour,
    }
}
