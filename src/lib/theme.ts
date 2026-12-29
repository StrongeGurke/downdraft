/** Fixed accents as hues; "current" follows the download speed. */
export const ACCENTS: Record<string, number> = { sky: 235, teal: 190, leaf: 150, sun: 85, ember: 45, rose: 5 };

const CALM = 235;
const STORM = 40;

export function hueFor(accent: string, speed: number): number {
  if (accent in ACCENTS) return ACCENTS[accent];
  // Logarithmic from about 100 KB/s to 100 MB/s.
  const force = Math.min(1, Math.max(0, Math.log10(Math.max(speed, 1) / 1e5) / 3));
  return CALM - (CALM - STORM) * force;
}

/** Decoration runs on "full", movement that explains something on "reduced". */
export const calm = () => document.documentElement.dataset.effects !== "full" || matchMedia("(prefers-reduced-motion: reduce)").matches;

const dark = matchMedia("(prefers-color-scheme: dark)");

export function applyTheme(theme: string) {
  const next = theme === "system" ? (dark.matches ? "dark" : "light") : theme;
  const root = document.documentElement;
  if (root.dataset.theme === next) return;
  const set = () => void (root.dataset.theme = next);
  if (root.dataset.theme && !document.hidden && root.dataset.effects !== "off") document.startViewTransition(set);
  else set();
}

export const onSystemTheme = (fn: () => void) => dark.addEventListener("change", fn);
