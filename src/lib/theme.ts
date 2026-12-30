/** Accents as hues. */
export const ACCENTS: Record<string, number> = { leaf: 155, teal: 195, sky: 245, violet: 295, rose: 5, ember: 45, sun: 85 };

export const hueFor = (accent: string) => ACCENTS[accent] ?? ACCENTS.leaf;

/** Each kind of thing has its own colour, so lists can be read at a glance. */
export const COLORS: Record<string, number> = {
  video: 300, audio: 350, image: 85, document: 245, ebook: 65, archive: 45, disk: 200, program: 265, subtitle: 175, font: 325, data: 215,
  model: 130, torrent: 155, other: 280, all: 245, active: 155, unfinished: 85, clock: 85, completed: 195, check: 195, failed: 20, alert: 20,
  queue: 265, cloud: 230, usenet: 45, remote: 230,
};

const dark = matchMedia("(prefers-color-scheme: dark)");

export function applyTheme(theme: string) {
  document.documentElement.dataset.theme = theme === "system" ? (dark.matches ? "dark" : "light") : theme;
}

export const onSystemTheme = (fn: () => void) => dark.addEventListener("change", fn);
