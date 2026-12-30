<!-- Progress of all segments at their real position in the file. -->
<script lang="ts">
  import type { Row } from "../lib/types";
  let { row, height = 5 }: { row: Row; height?: number } = $props();
  const segmented = $derived(row.total && row.segments.length > 0 && row.kind === "http" && row.stage === "transfer");
  const work = $derived(row.status === "active" && row.stage !== "transfer" && row.stage !== "cloud");
  const done = $derived(work && row.percent !== null ? row.percent / 100 : row.status === "completed" ? 1 : row.total ? Math.min(1, row.downloaded / row.total) : 0);
</script>

<div
  class="bar {row.status}"
  style:height="{height}px"
  role="progressbar"
  aria-valuemin="0"
  aria-valuemax="100"
  aria-valuenow={row.total ? Math.round(done * 100) : undefined}
  aria-label={row.fileName}
>
  {#if segmented}
    {#each row.segments as s (s.start)}
      <span style:left="{(s.start / row.total!) * 100}%" style:width="{((s.end - s.start) / row.total!) * 100}%">
        <i style:transform="scaleX({s.end > s.start ? (s.pos - s.start) / (s.end - s.start) : 0})"></i>
      </span>
    {/each}
  {:else if row.status === "active" && (work ? row.percent === null : !row.total)}
    <b></b>
  {:else}
    <span style:left="0" style:width="100%"><i style:transform="scaleX({done})"></i></span>
  {/if}
</div>

<style>
  .bar {
    position: relative;
    overflow: hidden;
    border-radius: 99px;
    background: var(--track);
  }
  span {
    position: absolute;
    inset-block: 0;
  }
  i {
    position: absolute;
    inset: 0;
    background: var(--a);
    transform-origin: left;
  }
  .active i {
    transition: transform 0.25s linear;
  }
  .paused i,
  .queued i {
    background: var(--dim);
  }
  .failed i {
    background: var(--bad);
  }
  b {
    position: absolute;
    inset-block: 0;
    width: 100%;
    opacity: 0.35;
    border-radius: inherit;
    background: var(--a);
  }
</style>
