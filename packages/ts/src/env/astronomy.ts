import type { ThemeId } from "../core/scene";

export type ResolvedTheme = ThemeId;
export type SceneTheme = ResolvedTheme | "dark" | "auto";
export type BackgroundStyle = "scenic" | "minimal" | "line" | "none";

export interface GeoLocation {
  lat: number;
  lon: number;
  tzOffsetMin?: number;
  label?: string;
}

export const TOKYO_LOCATION: Readonly<Required<GeoLocation>> = {
  lat: 35.6762,
  lon: 139.6503,
  tzOffsetMin: 540,
  label: "東京",
};

export interface CelestialPosition {
  altitudeDeg: number;
  azimuthDeg: number;
  screenX: number;
  skyY: number;
  visible: boolean;
}

export interface SkyAstronomy {
  date: Date;
  location: Required<GeoLocation>;
  dateLabel: string;
  localHours: number;
  localMinutes: number;
  timeLabel: string;
  sun: CelestialPosition;
  moon: CelestialPosition;
  moonPhase: number;
  moonAgeDays: number;
  moonPhaseNameJa: string;
  moonIllumination: number;
  autoTheme: Exclude<ResolvedTheme, "light">;
  twilightFactor: number;
  nightFactor: number;
  lightDir: readonly [number, number, number];
}

const DEG2RAD = Math.PI / 180;
const RAD2DEG = 180 / Math.PI;
const SYNODIC_MONTH = 29.530588853;

function clamp(v: number, lo: number, hi: number): number {
  return v < lo ? lo : v > hi ? hi : v;
}

function normDeg(deg: number): number {
  const m = deg % 360;
  return m < 0 ? m + 360 : m;
}

function toJulianDate(date: Date): number {
  return date.getTime() / 86400000 + 2440587.5;
}

function equatorialToHorizontal(
  raRad: number,
  decRad: number,
  jd: number,
  latRad: number,
  lonDeg: number,
): { altitudeDeg: number; azimuthDeg: number } {
  const d = jd - 2451545.0;
  const gmstDeg = normDeg(280.46061837 + 360.98564736629 * d);
  const lstRad = normDeg(gmstDeg + lonDeg) * DEG2RAD;
  const haRad = lstRad - raRad;

  const sinLat = Math.sin(latRad);
  const cosLat = Math.cos(latRad);
  const sinDec = Math.sin(decRad);
  const cosDec = Math.cos(decRad);
  const cosHa = Math.cos(haRad);
  const sinHa = Math.sin(haRad);

  const sinAlt = clamp(sinLat * sinDec + cosLat * cosDec * cosHa, -1, 1);
  const altRad = Math.asin(sinAlt);

  const azFromSouth = Math.atan2(sinHa, cosHa * sinLat - Math.tan(decRad) * cosLat);
  const azimuthDeg = normDeg(azFromSouth * RAD2DEG + 180);

  return { altitudeDeg: altRad * RAD2DEG, azimuthDeg };
}

function projectToSouthSky(altitudeDeg: number, azimuthDeg: number): CelestialPosition {
  let deltaS = azimuthDeg - 180;
  if (deltaS > 180) deltaS -= 360;
  if (deltaS < -180) deltaS += 360;

  const screenX = clamp(0.5 + (deltaS / 115) * 0.44, -0.1, 1.1);
  const normAlt = altitudeDeg / 76;
  const skyY =
    altitudeDeg >= 0
      ? 0.96 - Math.pow(clamp(normAlt, 0, 1.15), 0.78) * 0.84
      : 0.96 - (altitudeDeg / 20) * 0.35;

  const visible = altitudeDeg > -5.5 && screenX >= -0.04 && screenX <= 1.04;
  return { altitudeDeg, azimuthDeg, screenX, skyY, visible };
}

export function computeSkyAstronomy(
  date: Date = new Date(),
  location: GeoLocation = TOKYO_LOCATION,
): SkyAstronomy {
  const loc: Required<GeoLocation> = {
    lat: location.lat,
    lon: location.lon,
    tzOffsetMin: location.tzOffsetMin ?? Math.round(location.lon / 15) * 60,
    label: location.label ?? TOKYO_LOCATION.label,
  };

  const jd = toJulianDate(date);
  const d = jd - 2451545.0;
  const T = d / 36525.0;
  const latRad = loc.lat * DEG2RAD;
  const epsRad = (23.439291 - 0.0130042 * T) * DEG2RAD;

  const sunL0 = normDeg(280.46646 + 36000.76983 * T);
  const sunM = normDeg(357.52911 + 35999.05029 * T) * DEG2RAD;
  const sunC =
    (1.914602 - 0.004817 * T) * Math.sin(sunM) +
    0.019993 * Math.sin(2 * sunM) +
    0.000289 * Math.sin(3 * sunM);
  const sunLonRad = normDeg(sunL0 + sunC) * DEG2RAD;

  const sunRa = Math.atan2(
    Math.cos(epsRad) * Math.sin(sunLonRad),
    Math.cos(sunLonRad),
  );
  const sunDec = Math.asin(Math.sin(epsRad) * Math.sin(sunLonRad));
  const sunHoriz = equatorialToHorizontal(sunRa, sunDec, jd, latRad, loc.lon);
  const refract =
    sunHoriz.altitudeDeg > -2 && sunHoriz.altitudeDeg < 15
      ? 0.56 / Math.tan((sunHoriz.altitudeDeg + 7.31 / (sunHoriz.altitudeDeg + 4.4)) * DEG2RAD) / 60
      : 0;
  const sun = projectToSouthSky(sunHoriz.altitudeDeg + refract, sunHoriz.azimuthDeg);

  const moonL = normDeg(218.3164477 + 13.17639648 * d);
  const moonD = normDeg(297.8501921 + 12.19074912 * d) * DEG2RAD;
  const moonM = normDeg(134.9633964 + 13.06499295 * d) * DEG2RAD;
  const moonF = normDeg(93.272095 + 13.22935024 * d) * DEG2RAD;

  const moonLonDeg =
    moonL +
    6.288774 * Math.sin(moonM) +
    1.274027 * Math.sin(2 * moonD - moonM) +
    0.658314 * Math.sin(2 * moonD) +
    0.213618 * Math.sin(2 * moonM) -
    0.185116 * Math.sin(sunM) -
    0.114332 * Math.sin(2 * moonF);
  const moonLatDeg =
    5.128122 * Math.sin(moonF) +
    0.280602 * Math.sin(moonM + moonF) +
    0.277693 * Math.sin(moonM - moonF) +
    0.173237 * Math.sin(2 * moonD - moonF);

  const mLon = normDeg(moonLonDeg) * DEG2RAD;
  const mLat = moonLatDeg * DEG2RAD;
  const moonRa = Math.atan2(
    Math.sin(mLon) * Math.cos(epsRad) - Math.tan(mLat) * Math.sin(epsRad),
    Math.cos(mLon),
  );
  const moonDec = Math.asin(
    Math.sin(mLat) * Math.cos(epsRad) + Math.cos(mLat) * Math.sin(epsRad) * Math.sin(mLon),
  );
  const moonHoriz = equatorialToHorizontal(moonRa, moonDec, jd, latRad, loc.lon);
  const moonAlt = moonHoriz.altitudeDeg - 0.95 * Math.cos(moonHoriz.altitudeDeg * DEG2RAD);
  const moon = projectToSouthSky(moonAlt, moonHoriz.azimuthDeg);

  const elongationDeg = normDeg(moonLonDeg - (sunL0 + sunC));
  const moonPhase = elongationDeg / 360;
  const moonAgeDays = moonPhase * SYNODIC_MONTH;
  const moonIllumination = (1 - Math.cos(elongationDeg * DEG2RAD)) * 0.5;

  const localMs = date.getTime() + loc.tzOffsetMin * 60000;
  const localD = new Date(localMs);
  const localHours = localD.getUTCHours();
  const localMinutes = localD.getUTCMinutes();
  const dateLabel = `${localD.getUTCFullYear()}-${String(localD.getUTCMonth() + 1).padStart(2, "0")}-${String(localD.getUTCDate()).padStart(2, "0")}`;
  const timeLabel = `${String(localHours).padStart(2, "0")}:${String(localMinutes).padStart(2, "0")}`;
  const moonPhaseNameJa = moonAgeToJapaneseName(moonAgeDays);

  const sAlt = sun.altitudeDeg;
  let autoTheme: Exclude<ResolvedTheme, "light">;
  if (sAlt < -5.5) {
    autoTheme = "night";
  } else if (sAlt < 13) {
    autoTheme = sun.azimuthDeg < 180 ? "morning" : "sunset";
  } else {
    autoTheme = "day";
  }

  const twilightFactor = clamp(1 - Math.abs(sAlt - 2) / 11, 0, 1);
  const nightFactor = clamp((-sAlt - 1) / 9, 0, 1);

  const activeBody = sAlt > -4 ? sun : moon.altitudeDeg > 0 ? moon : null;
  let lx = -0.34;
  let ly = 0.72;
  let lz = 0.6;
  if (activeBody) {
    const horiz = clamp((activeBody.screenX - 0.5) * 1.9, -0.88, 0.88);
    const elev = clamp(activeBody.altitudeDeg / 65, 0.14, 0.92);
    const forward = 0.48;
    const len = Math.hypot(horiz, elev, forward) || 1;
    lx = horiz / len;
    ly = elev / len;
    lz = forward / len;
  }

  return {
    date,
    location: loc,
    dateLabel,
    localHours,
    localMinutes,
    timeLabel,
    sun,
    moon,
    moonPhase,
    moonAgeDays,
    moonPhaseNameJa,
    moonIllumination,
    autoTheme,
    twilightFactor,
    nightFactor,
    lightDir: [lx, ly, lz],
  };
}

export function moonAgeToJapaneseName(ageDays: number): string {
  const a = ((ageDays % SYNODIC_MONTH) + SYNODIC_MONTH) % SYNODIC_MONTH;
  if (a < 1.2 || a >= 28.4) return "新月";
  if (a < 2.5) return "繊月";
  if (a < 5.2) return "三日月";
  if (a < 8.6) return "上弦";
  if (a < 12.2) return "十日夜";
  if (a < 13.8) return "十三夜";
  if (a < 15.8) return "満月";
  if (a < 17.2) return "十六夜";
  if (a < 19.5) return "居待月";
  if (a < 23.6) return "下弦";
  return "有明月";
}

export function getMoonAge(
  dateInput: Date | string,
  location: GeoLocation = TOKYO_LOCATION,
): {
  dateLabel: string;
  moonAgeDays: number;
  moonPhase: number;
  moonIllumination: number;
  moonPhaseNameJa: string;
} {
  let d: Date;
  if (dateInput instanceof Date) {
    d = dateInput;
  } else if (/^\d{4}-\d{2}-\d{2}$/.test(dateInput.trim())) {
    const tzOffsetMin = location.tzOffsetMin ?? Math.round(location.lon / 15) * 60;
    const [y, m, day] = dateInput.trim().split("-").map(Number);
    d = new Date(Date.UTC(y, m - 1, day, 12, 0, 0) - tzOffsetMin * 60000);
  } else {
    d = resolveTimeInput(dateInput, location);
  }
  const astro = computeSkyAstronomy(d, location);
  return {
    dateLabel: astro.dateLabel,
    moonAgeDays: astro.moonAgeDays,
    moonPhase: astro.moonPhase,
    moonIllumination: astro.moonIllumination,
    moonPhaseNameJa: astro.moonPhaseNameJa,
  };
}

export function resolveTimeInput(
  input: Date | string | number,
  location: GeoLocation = TOKYO_LOCATION,
  baseDate: Date = new Date(),
): Date {
  if (input instanceof Date) return new Date(input.getTime());

  const tzOffsetMin = location.tzOffsetMin ?? Math.round(location.lon / 15) * 60;

  if (typeof input === "number" && Number.isFinite(input)) {
    const mins = ((input % 1440) + 1440) % 1440;
    const h = Math.floor(mins / 60);
    const m = Math.floor(mins % 60);
    const s = Math.round((mins - Math.floor(mins)) * 60);
    const localBase = new Date(baseDate.getTime() + tzOffsetMin * 60000);
    const utcMs =
      Date.UTC(
        localBase.getUTCFullYear(),
        localBase.getUTCMonth(),
        localBase.getUTCDate(),
        h,
        m,
        s,
      ) -
      tzOffsetMin * 60000;
    return new Date(utcMs);
  }

  if (typeof input === "string") {
    const trimmed = input.trim();
    const ymd = /^(\d{4})-(\d{2})-(\d{2})$/.exec(trimmed);
    if (ymd) {
      const localBase = new Date(baseDate.getTime() + tzOffsetMin * 60000);
      const utcMs =
        Date.UTC(
          Number(ymd[1]),
          Number(ymd[2]) - 1,
          Number(ymd[3]),
          localBase.getUTCHours(),
          localBase.getUTCMinutes(),
          localBase.getUTCSeconds(),
        ) -
        tzOffsetMin * 60000;
      return new Date(utcMs);
    }
    const hm = /^(\d{1,2}):(\d{2})(?::(\d{2}))?$/.exec(trimmed);
    if (hm) {
      const h = clamp(Number(hm[1]), 0, 23);
      const m = clamp(Number(hm[2]), 0, 59);
      const s = hm[3] ? clamp(Number(hm[3]), 0, 59) : 0;
      const localBase = new Date(baseDate.getTime() + tzOffsetMin * 60000);
      const utcMs =
        Date.UTC(
          localBase.getUTCFullYear(),
          localBase.getUTCMonth(),
          localBase.getUTCDate(),
          h,
          m,
          s,
        ) -
        tzOffsetMin * 60000;
      return new Date(utcMs);
    }
    const parsed = new Date(trimmed);
    if (!Number.isNaN(parsed.getTime())) return parsed;
  }

  return baseDate;
}

export function resolveTheme(theme: SceneTheme): ResolvedTheme {
  if (theme === "dark") return "night";
  if (theme !== "auto") return theme;
  const hour = new Date().getHours();
  if (hour >= 5 && hour < 9) return "morning";
  if (hour >= 9 && hour < 17) return "day";
  if (hour >= 17 && hour < 20) return "sunset";
  return "night";
}

export function azimuthToJapanese(azDeg: number): string {
  const dirs = ["北", "北東", "東", "南東", "南", "南西", "西", "北西"];
  return dirs[Math.round(normDeg(azDeg) / 45) % 8];
}
