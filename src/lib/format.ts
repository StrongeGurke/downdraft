import { locale } from "./i18n.svelte";

const UNITS = ["B", "KB", "MB", "GB", "TB"];
const formats = new Map<string, Intl.NumberFormat>();

function number(value: number, digits: number): string {
  const key = `${locale.lang}${digits}`;
  let f = formats.get(key);
  if (!f) {
    f = new Intl.NumberFormat(locale.lang, { minimumFractionDigits: digits, maximumFractionDigits: digits });
    formats.set(key, f);
  }
  return f.format(value);
}

/** Splits a byte count so value and unit can be styled separately. */
export function parts(bytes: number): [string, string] {
  let unit = 0;
  while (bytes >= 1000 && unit < UNITS.length - 1) {
    bytes /= 1024;
    unit++;
  }
  return [number(bytes, unit === 0 || bytes >= 100 ? 0 : bytes >= 10 ? 1 : 2), UNITS[unit]];
}

export const decimal = (value: number) => number(value, 2);
export const size = (bytes: number) => parts(bytes).join("\u00a0");
export const rate = (bytes: number) => `${size(bytes)}/s`;

export function duration(seconds: number): string {
  const s = Math.max(1, Math.round(seconds));
  if (s < 60) return `${s} s`;
  // Seconds are noise as soon as it takes a few minutes.
  if (s < 180) return `${Math.floor(s / 60)} min ${s % 60} s`;
  if (s < 3600) return `${Math.round(s / 60)} min`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min`;
  const d = Math.floor(s / 86400);
  return `${d} ${locale.lang === "de" ? "T" : "d"} ${Math.floor((s % 86400) / 3600)} h`;
}

export const date = (ms: number) =>
  new Intl.DateTimeFormat(locale.lang, { dateStyle: "medium", timeStyle: "short" }).format(ms);

export const percent = (done: number, total: number, digits = 1) =>
  `${number(Math.min(100, (done / total) * 100), digits)} %`;

export function host(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

/** Something readable for an address that has not been looked up yet. */
export function linkName(url: string): string {
  const magnet = /^magnet:/i.test(url);
  const name = magnet ? (/[?&]dn=([^&]*)/.exec(url)?.[1].replace(/\+/g, " ") ?? "Magnet") : url.split(/[?#]/)[0].split("/").pop()!;
  try {
    return decodeURIComponent(name) || host(url);
  } catch {
    return name;
  }
}

export const folder = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

export const extension = (name: string) => {
  const i = name.lastIndexOf(".");
  return i > 0 && name.length - i <= 6 ? name.slice(i + 1).toUpperCase() : "•";
};
