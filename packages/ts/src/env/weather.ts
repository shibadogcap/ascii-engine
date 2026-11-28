import { type GeoLocation, TOKYO_LOCATION } from "./astronomy";

export type WeatherKind = "clear" | "cloudy" | "rain" | "snow";
export type WeatherOption = WeatherKind | "auto";

export interface WeatherSnapshot {
  kind: WeatherKind;
  labelJa: string;
  cloudCover: number;
  temperatureC?: number;
  wmoCode?: number;
  source: "live" | "manual" | "fallback";
}

export interface LocationWeatherForecast {
  fetchedAt: number;
  current: WeatherSnapshot;
  hourly: Array<WeatherSnapshot | null>;
}

export const WEATHER_LABELS_JA: Record<WeatherKind, string> = {
  clear: "晴れ",
  cloudy: "くもり",
  rain: "雨",
  snow: "雪",
};

export function wmoCodeToWeatherKind(code: number, cloudCoverPct = 0): WeatherKind {
  if ((code >= 71 && code <= 77) || code === 85 || code === 86) {
    return "snow";
  }
  if (
    (code >= 51 && code <= 67) ||
    (code >= 80 && code <= 82) ||
    (code >= 95 && code <= 99)
  ) {
    return "rain";
  }
  if (code === 2 || code === 3 || code === 45 || code === 48 || cloudCoverPct >= 65) {
    return "cloudy";
  }
  return "clear";
}

export function makeManualWeather(
  kind: WeatherKind,
  source: "manual" | "fallback" = "manual",
): WeatherSnapshot {
  const cloudCover =
    kind === "clear" ? 0.25 : kind === "cloudy" ? 0.82 : kind === "rain" ? 0.92 : 0.78;
  return {
    kind,
    labelJa: WEATHER_LABELS_JA[kind],
    cloudCover,
    source,
  };
}

export async function fetchLocationWeather(
  location: GeoLocation = TOKYO_LOCATION,
  timeoutMs = 5000,
): Promise<LocationWeatherForecast> {
  const lat = location.lat.toFixed(4);
  const lon = location.lon.toFixed(4);
  const tz =
    location.tzOffsetMin === 540 || location.label === "東京"
      ? "Asia%2FTokyo"
      : "auto";
  const url =
    `https://api.open-meteo.com/v1/forecast` +
    `?latitude=${lat}&longitude=${lon}` +
    `&current=temperature_2m,weather_code,cloud_cover` +
    `&hourly=temperature_2m,weather_code,cloud_cover` +
    `&timezone=${tz}&forecast_days=1`;

  const ctrl = typeof AbortController !== "undefined" ? new AbortController() : null;
  const timer = ctrl ? setTimeout(() => ctrl.abort(), timeoutMs) : null;

  try {
    const res = await fetch(url, ctrl ? { signal: ctrl.signal } : undefined);
    if (!res.ok) throw new Error(`Weather HTTP ${res.status}`);
    const data = (await res.json()) as {
      current?: {
        temperature_2m?: number;
        weather_code?: number;
        cloud_cover?: number;
      };
      hourly?: {
        time?: string[];
        temperature_2m?: number[];
        weather_code?: number[];
        cloud_cover?: number[];
      };
    };

    const curCode = data.current?.weather_code ?? 0;
    const curCloud = data.current?.cloud_cover ?? 20;
    const curKind = wmoCodeToWeatherKind(curCode, curCloud);
    const current: WeatherSnapshot = {
      kind: curKind,
      labelJa: WEATHER_LABELS_JA[curKind],
      cloudCover: Math.max(0, Math.min(1, curCloud / 100)),
      temperatureC:
        typeof data.current?.temperature_2m === "number"
          ? Math.round(data.current.temperature_2m * 10) / 10
          : undefined,
      wmoCode: curCode,
      source: "live",
    };

    const hourly: Array<WeatherSnapshot | null> = new Array(24).fill(null);
    const times = data.hourly?.time ?? [];
    const codes = data.hourly?.weather_code ?? [];
    const clouds = data.hourly?.cloud_cover ?? [];
    const temps = data.hourly?.temperature_2m ?? [];

    for (let i = 0; i < Math.min(24, times.length); i++) {
      const m = /T(\d{2}):/.exec(times[i]);
      const hour = m ? Number(m[1]) : i;
      if (hour < 0 || hour > 23) continue;
      const code = codes[i] ?? curCode;
      const cloudPct = clouds[i] ?? curCloud;
      const kind = wmoCodeToWeatherKind(code, cloudPct);
      hourly[hour] = {
        kind,
        labelJa: WEATHER_LABELS_JA[kind],
        cloudCover: Math.max(0, Math.min(1, cloudPct / 100)),
        temperatureC:
          typeof temps[i] === "number" ? Math.round(temps[i] * 10) / 10 : undefined,
        wmoCode: code,
        source: "live",
      };
    }

    return { fetchedAt: Date.now(), current, hourly };
  } finally {
    if (timer !== null) clearTimeout(timer);
  }
}
