<!-- One bar per second and a line for the disk. Drawn only when a value arrives. -->
<script lang="ts">
  import { HISTORY } from "../lib/store.svelte";
  let { bars, line = [], theme }: { bars: number[]; line?: number[]; theme: string } = $props();
  let canvas: HTMLCanvasElement;
  let box = $state([0, 0]);

  $effect(() => {
    const watch = new ResizeObserver(() => (box = [canvas.clientWidth, canvas.clientHeight]));
    watch.observe(canvas);
    return () => watch.disconnect();
  });
  $effect(() => {
    const [w, h] = box;
    void theme;
    if (!w) return;
    const ratio = devicePixelRatio;
    canvas.width = Math.round(w * ratio);
    canvas.height = Math.round(h * ratio);
    const ctx = canvas.getContext("2d")!;
    const style = getComputedStyle(canvas);
    // Whole device pixels keep every bar equally wide and sharp.
    const step = Math.max(2, Math.floor(canvas.width / HISTORY));
    const gap = Math.max(1, Math.round(step * 0.28));
    const top = Math.max(...bars, ...line, 1) * 1.08;
    const y = (v: number) => Math.round((1 - v / top) * (canvas.height - ratio));
    ctx.fillStyle = style.getPropertyValue("--a");
    bars.forEach((v, i) => {
      const x = canvas.width - (bars.length - i) * step;
      if (v > 0 && x >= 0) ctx.fillRect(x, y(v), step - gap, canvas.height - y(v));
    });
    ctx.strokeStyle = style.getPropertyValue("--gold");
    ctx.lineWidth = 1.5 * ratio;
    ctx.lineJoin = "round";
    ctx.beginPath();
    line.forEach((v, i) => {
      const x = canvas.width - (line.length - i - 0.5) * step;
      if (x >= 0) ctx.lineTo(x, Math.min(y(v), canvas.height - ratio));
    });
    if (line.some((v) => v)) ctx.stroke();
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
