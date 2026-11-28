//! Current weather from Open-Meteo, fetched with curl so the binary stays dependency-free.

use std::process::Command;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Clear,
    Cloudy,
    Rain,
    Snow,
}

#[derive(Clone, Copy, Debug)]
pub struct Weather {
    pub kind: Kind,
    pub cloud: f64,
    pub temp: Option<f64>,
}

pub fn manual(kind: Kind) -> Weather {
    let cloud = match kind {
        Kind::Clear => 0.25,
        Kind::Cloudy => 0.82,
        Kind::Rain => 0.92,
        Kind::Snow => 0.78,
    };
    Weather {
        kind,
        cloud,
        temp: None,
    }
}

pub fn parse_kind(s: &str) -> Option<Kind> {
    match s {
        "clear" => Some(Kind::Clear),
        "cloudy" => Some(Kind::Cloudy),
        "rain" => Some(Kind::Rain),
        "snow" => Some(Kind::Snow),
        _ => None,
    }
}

fn json_number(s: &str, key: &str) -> Option<f64> {
    let i = s.find(key)?;
    let rest = &s[i + key.len()..];
    let mut out = String::new();
    for c in rest.chars() {
        if c.is_ascii_digit() || c == '-' || c == '.' {
            out.push(c);
        } else if !out.is_empty() {
            break;
        } else if c == ':' || c == ' ' || c == 'n' || c == 'u' || c == 'l' {
            continue;
        } else {
            break;
        }
    }
    out.parse().ok()
}

fn kind_from_code(code: i32, cloud: f64) -> Kind {
    if (71..=77).contains(&code) || code == 85 || code == 86 {
        return Kind::Snow;
    }
    if (51..=67).contains(&code) || (80..=82).contains(&code) || code >= 95 {
        return Kind::Rain;
    }
    if code == 45 || code == 48 {
        return Kind::Cloudy;
    }
    if code >= 2 && cloud >= 55.0 {
        return Kind::Cloudy;
    }
    if cloud >= 75.0 {
        return Kind::Cloudy;
    }
    Kind::Clear
}

fn json_array(s: &str, key: &str) -> Option<Vec<Option<f64>>> {
    let marker = format!("\"{key}\":");
    let i = s.find(&marker)?;
    let rest = &s[i + marker.len()..];
    let start = rest.find('[')?;
    let end = rest.find(']')?;
    let body = &rest[start + 1..end];
    Some(
        body.split(',')
            .map(|t| t.trim().parse::<f64>().ok())
            .collect(),
    )
}

pub fn fetch(lat: f64, lon: f64) -> Option<Weather> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code,cloud_cover&hourly=temperature_2m,weather_code,cloud_cover&forecast_days=1&timezone=auto"
    );
    let out = Command::new("curl")
        .args(["-s", "--max-time", "8", &url])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let body = String::from_utf8_lossy(&out.stdout);
    let hourly = &body[body.find("\"hourly\":{")?..];
    let codes = json_array(hourly, "weather_code")?;
    let clouds = json_array(hourly, "cloud_cover")?;
    let temps = json_array(hourly, "temperature_2m")?;
    let offset = json_number(&body, "\"utc_offset_seconds\":").unwrap_or(0.0) as i64;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let hour = ((now + offset) / 3600).rem_euclid(24) as usize;
    let code = codes.get(hour).and_then(|v| *v).unwrap_or(0.0) as i32;
    let cloud = clouds.get(hour).and_then(|v| *v).unwrap_or(0.0);
    let temp = temps.get(hour).and_then(|v| *v);
    Some(Weather {
        kind: kind_from_code(code, cloud),
        cloud: (cloud / 100.0).clamp(0.0, 1.0),
        temp,
    })
}
