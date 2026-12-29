import { cubicOut } from "svelte/easing";
import type { TransitionConfig } from "svelte/transition";

const off = () => document.documentElement.dataset.effects === "off" || matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Overshoots a little before it settles. */
const spring = (t: number) => 1 - Math.exp(-6.5 * t) * Math.cos(9 * t) * (1 - t);

/** Dialogs and menus grow into place and leave quickly. */
export function pop(_: Element, { from = 0.92, y = 18 } = {}, { direction = "in" }: { direction?: string } = {}): TransitionConfig {
  if (off()) return { duration: 0 };
  const entering = direction === "in";
  return {
    duration: entering ? 420 : 140,
    easing: entering ? spring : cubicOut,
    css: (t) => `opacity: ${Math.min(1, t * (entering ? 2.5 : 1))}; transform: translateY(${(1 - t) * y}px) scale(${from + (1 - from) * t})`,
  };
}

/** Pages slide in from the side they were called from. */
export const slideIn = (_: Element, { x = 28 } = {}): TransitionConfig => ({
  duration: off() ? 0 : 320,
  easing: cubicOut,
  css: (t) => `opacity: ${t}; transform: translateX(${(1 - t) * x}px)`,
});

/** A row that has been removed; rows scrolled out of view just vanish. */
export const leave = (_: Element, { gone }: { gone: () => boolean }): TransitionConfig =>
  gone() && !off() ? { duration: 240, easing: cubicOut, css: (t, u) => `opacity: ${t}; translate: ${u * 60}px 0` } : { duration: 0 };
