import { cubicOut } from "svelte/easing";
import type { TransitionConfig } from "svelte/transition";

/** Everything that moves belongs to the island; the rest of the app switches at once. */
export const still = () => document.documentElement.dataset.effects === "off" || matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Settles softly with a hint of overshoot. */
const spring = (t: number) => 1 - Math.exp(-7 * t) * Math.cos(6 * t) * (1 - t);

/** Dialogs grow out of the island and go back into it. */
export function emerge(node: Element, _: object = {}, { direction = "in" }: { direction?: string } = {}): TransitionConfig {
  if (still()) return { duration: 0 };
  const from = document.getElementById("island")?.getBoundingClientRect();
  const to = node.getBoundingClientRect();
  if (!from || !to.width) return { duration: 0 };
  const y = from.top + from.height / 2 - (to.top + to.height / 2);
  const s = Math.max(0.3, from.width / to.width);
  const entering = direction === "in";
  return {
    duration: entering ? 380 : 170,
    easing: entering ? spring : cubicOut,
    css: (t) => `opacity: ${Math.min(1, t * (entering ? 3 : 1.4))}; transform: translateY(${(1 - t) * y}px) scale(${s + (1 - s) * t})`,
  };
}

/** Contents of the island give way to each other. */
export const swap = (_: Element, { delay = 0 } = {}): TransitionConfig =>
  still() ? { duration: 0 } : { delay, duration: 150, easing: cubicOut, css: (t) => `opacity: ${t}` };
