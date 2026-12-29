<!-- Throughput as a current: streaks drift below the speed curve, their pace and
     length follow the real speed. Nothing is drawn while nothing moves. -->
<script lang="ts">
  import { HISTORY } from "../lib/store.svelte";

  let { history, streaks = 0 }: { history: number[]; streaks?: number } = $props();
  let canvas: HTMLCanvasElement;
  const SAMPLE = 250;
  const calm = matchMedia("(prefers-reduced-motion: reduce)");

  let wake = () => {};
  let arrived = 0;
  $effect(() => {
    void history;
    arrived = performance.now();
    wake();
  });

  $effect(() => {
    const ctx = canvas.getContext("2d")!;
    const lines = Array.from({ length: streaks }, () => ({ x: Math.random(), y: Math.random(), pace: 0.5 + Math.random(), size: 0.4 + Math.random() }));
    let [w, h, top, energy, frame, before] = [0, 0, 1, 0, 0, 0];

    const resize = new ResizeObserver(() => {
      const ratio = devicePixelRatio;
      w = canvas.clientWidth;
      h = canvas.clientHeight;
      canvas.width = w * ratio;
      canvas.height = h * ratio;
      ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
      wake();
    });
    resize.observe(canvas);

    function draw(now: number) {
      const dt = Math.min(0.05, (now - before) / 1000);
      before = now;
      const peak = Math.max(...history, 1);
      top += (peak * 1.15 - top) * Math.min(1, dt * 4);
      if (peak > top) top = peak;
      const speed = history.at(-1) ?? 0;
      const target = speed ? Math.min(1, Math.log10(1 + speed / 2e4) / 3.7) : 0;
      energy += (target - energy) * Math.min(1, dt * 2.5);

      ctx.clearRect(0, 0, w, h);
      const color = getComputedStyle(canvas).getPropertyValue("--a");
      if (history.length > 1) {
        const step = w / (HISTORY - 2);
        const slide = calm.matches ? 1 : Math.min(1, (now - arrived) / SAMPLE);
        const x = (i: number) => w - (history.length - 2 - i + slide) * step;
        const y = (v: number) => h - (v / top) * (h - 14);
        const curve = new Path2D();
        curve.moveTo(x(0), y(history[0]));
        for (let i = 1; i < history.length; i++) {
          const mx = (x(i - 1) + x(i)) / 2;
          curve.bezierCurveTo(mx, y(history[i - 1]), mx, y(history[i]), x(i), y(history[i]));
        }
        const area = new Path2D(curve);
        area.lineTo(x(history.length - 1), h);
        area.lineTo(x(0), h);
        area.closePath();
        const fill = ctx.createLinearGradient(0, 0, 0, h);
        fill.addColorStop(0, color);
        fill.addColorStop(1, "transparent");
        ctx.globalAlpha = 0.2;
        ctx.fillStyle = fill;
        ctx.fill(area);

        ctx.strokeStyle = color;
        ctx.save();
        ctx.clip(area);
        ctx.lineCap = "round";
        for (const l of lines) {
          l.x += dt * l.pace * (0.03 + energy * 0.42);
          if (l.x > 1.15) Object.assign(l, { x: -0.15, y: Math.random() });
          const length = (14 + energy * 90) * l.size;
          const path = (px: number) => 6 + l.y * (h - 8) + Math.sin(px / 95 + l.y * 9) * 7;
          ctx.globalAlpha = energy * 0.5 * l.size * l.pace;
          ctx.lineWidth = 0.8 + l.size * 0.9;
          ctx.beginPath();
          for (let k = 0; k <= 6; k++) {
            const px = l.x * w - length * (1 - k / 6);
            ctx.lineTo(px, path(px));
          }
          ctx.stroke();
        }
        ctx.restore();
        ctx.globalAlpha = 0.9;
        ctx.lineWidth = 1.5;
        ctx.stroke(curve);
        ctx.globalAlpha = 1;
      }
      // Sleep once everything has settled.
      const moving = now - arrived < SAMPLE * 1.5 || (energy > 0.004 && !calm.matches);
      frame = moving && !document.hidden ? requestAnimationFrame(draw) : 0;
    }
    wake = () => {
      if (!frame && w) {
        before = performance.now();
        frame = requestAnimationFrame(draw);
      }
    };
    document.addEventListener("visibilitychange", wake);
    wake();
    return () => {
      cancelAnimationFrame(frame);
      resize.disconnect();
      document.removeEventListener("visibilitychange", wake);
      wake = () => {};
    };
  });
</script>

<canvas bind:this={canvas} aria-hidden="true"></canvas>

<style>
  canvas {
    display: block;
    width: 100%;
    height: 100%;
  }
</style>
