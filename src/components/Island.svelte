<!-- The one place that moves. It tells what is going on, opens on a click, and
     dialogs grow out of it. Only its own small box changes size, so the rest of
     the window is never laid out again. -->
<script lang="ts">
  import face from "../mascot/face.webp";
  import napping from "../mascot/face-nap.webp";
  import { api } from "../lib/api";
  import { duration, percent, rate } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { still, swap } from "../lib/motion";
  import { store } from "../lib/store.svelte";
  import Bar from "./Bar.svelte";
  import Icon from "./Icon.svelte";

  const notice = $derived(store.toasts[0]);
  const installing = $derived(Object.entries(store.installing)[0]);
  const component = $derived(store.components.find((c) => c.id === installing?.[0]));
  const known = $derived(store.active.filter((r) => r.total));
  const share = $derived(known.length ? known.reduce((s, r) => s + r.downloaded, 0) / known.reduce((s, r) => s + r.total!, 0) : null);
  // Drawn once unseen at the start, so that the first opening is smooth, too.
  let warm = $state(true);
  setTimeout(() => (warm = false), 350);
  const now = $derived(
    warm ? "open" : store.dropping ? "drop" : notice ? `notice${notice.id}` : store.island ? "open" : installing ? "install" : store.active.length ? "active" : store.seeding.length ? "seed" : "idle",
  );
  const kind = $derived(now.startsWith("notice") ? "notice" : now);
  let width = $state(0);
  let height = $state(0);
  const ids = (...s: string[]) => store.all.filter((r) => s.includes(r.status)).map((r) => r.id);

  // Dialogs lie above everything else, so the island has to be raised again.
  let shell = $state<HTMLElement>();
  $effect(() => {
    void [store.dialog, store.asking];
    const timer = setTimeout(() => shell && (shell.matches(":popover-open") && shell.hidePopover(), shell.showPopover()));
    return () => clearTimeout(timer);
  });

  function away(e: PointerEvent) {
    if (store.island && !(e.target as Element).closest("#island")) store.island = false;
  }
  function measure(node: HTMLElement) {
    // The newest contents decide, also while the old ones still fade out.
    const watch = new ResizeObserver(() => ([width, height] = [node.offsetWidth, node.offsetHeight]));
    watch.observe(node);
    return () => watch.disconnect();
  }
</script>

<svelte:window onpointerdown={away} onkeydown={(e) => e.key === "Escape" && (store.island = false)} />

{#snippet ring(value: number)}
  <svg class="ring" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="9.5" /><circle class="value" cx="12" cy="12" r="9.5" pathLength="100" stroke-dasharray="{value * 100} 100" /></svg>
{/snippet}

<div id="island" popover="manual" bind:this={shell} class={["island", kind === "open" && "large", !still() && !warm && "moves", warm && "warm"]} style:width="{width + 2}px" style:height="{height + 2}px" role="status">
  {#key now}
    <div class="inner {kind}" {@attach measure} in:swap={{ delay: 60 }} out:swap>
      {#if kind === "drop"}
        <Icon name="download" /><b>{t("dropHere")}</b>
      {:else if kind === "notice" && notice}
        {#if store.settings.mascot}<img src={face} alt="" />{:else}<Icon name={notice.tone === "bad" ? "alert" : notice.tone === "good" ? "check" : "info"} />{/if}
        <span class={["text", notice.tone]}>{notice.text}</span>
        {#if notice.action}<button class="btn main" onclick={() => (notice.action!.run(), store.dismiss(notice.id))}>{notice.action.label}</button>{/if}
        <button class="icon" aria-label={t("close")} onclick={() => store.dismiss(notice.id)}><Icon name="x" /></button>
      {:else if kind === "open"}
        <div class="head">
          {#if store.settings.mascot}<img src={store.active.length ? face : napping} alt="" />{/if}
          <b>{store.active.length ? rate(store.now.speed) : t("idle")}</b>
          <button class="icon" disabled={!ids("paused", "failed").length} title={t("resumeAll")} aria-label={t("resumeAll")} onclick={() => store.run(api.resume(ids("paused", "failed")))}><Icon name="play" /></button>
          <button class="icon" disabled={!ids("active", "queued").length} title={t("pauseAll")} aria-label={t("pauseAll")} onclick={() => store.run(api.pause(ids("active", "queued")))}><Icon name="pause" /></button>
          <button class="icon" title={t("close")} aria-label={t("close")} onclick={() => (store.island = false)}><Icon name="x" /></button>
        </div>
        {#each store.active.slice(0, 4) as r (r.id)}
          <div class="job">
            <span class="name">{r.fileName}</span><span class="dim">{r.stage === "transfer" ? rate(r.speed) : t(`stage_${r.stage}`)}</span>
            <Bar row={r} height={4} />
          </div>
        {/each}
        {#if store.active.length > 4}<p class="dim">{t("nMore", store.active.length - 4)}</p>{/if}
        {#if store.seeding.length}<p class="dim">{t("nSeeding", store.seeding.length)}, {t("uploads", rate(store.now.up))}</p>{/if}
        <div class="row">
          <button class={["btn", store.settings.limitEnabled && "on"]} aria-pressed={store.settings.limitEnabled} onclick={() => store.change({ limitEnabled: !store.settings.limitEnabled })}><Icon name="gauge" />{store.settings.limitEnabled ? t("limitOn", rate(store.settings.speedLimit)) : t("limitOff")}</button>
          <button class="btn main" onclick={() => ((store.island = false), store.openAdd())}><Icon name="plus" />{t("add")}</button>
        </div>
      {:else}
        <button class="pill" aria-expanded="false" onclick={() => (store.island = true)}>
          {#if store.settings.mascot}<img src={kind === "idle" ? napping : face} alt="" />{/if}
          {#if kind === "install" && component}
            <span>{component.name}</span>{@render ring(Math.min(1, installing[1] / component.size))}
          {:else if kind === "active"}
            <b>{rate(store.now.speed)}</b>
            {#if store.remaining}<span class="dim">{t("left", duration(store.remaining))}</span>{/if}
            {#if share !== null}<span class="dim">{percent(share, 1, 0)}</span>{@render ring(share)}{/if}
          {:else if kind === "seed"}
            <Icon name="upload" /><b>{rate(store.now.up)}</b><span class="dim">{t("nSeeding", store.seeding.length)}</span>
          {:else}<span class="dim">{t("idle")}</span>{/if}
        </button>
      {/if}
    </div>
  {/key}
</div>

<style>
  .island {
    position: fixed;
    inset: 8px auto auto 50%;
    margin: 0;
    padding: 0;
    color: inherit;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: 19px;
    background: var(--raised);
    box-shadow: 0 4px 18px oklch(0.1 0.03 285 / 0.28);
    transform: translateX(-50%);
    contain: layout paint style;
  }
  .warm {
    opacity: 0.01;
    pointer-events: none;
  }
  .moves {
    /* Overshoots once and settles. */
    transition: width 0.42s var(--soft), height 0.42s var(--soft);
    --soft: linear(0, 0.09 5%, 0.33 11%, 0.72 21%, 0.95 30%, 1.03 38%, 1.035 45%, 1.01 60%, 1);
  }
  .inner {
    position: absolute;
    top: 0;
    left: 50%;
    display: flex;
    align-items: center;
    gap: 10px;
    width: max-content;
    max-width: min(560px, calc(100vw - 40px));
    min-height: 36px;
    transform: translateX(-50%);
    white-space: nowrap;
  }
  img {
    width: 26px;
    height: 26px;
    flex: none;
    border-radius: 50%;
    background: var(--a-soft);
  }
  .pill {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 36px;
    padding: 0 14px 0 5px;
    border: 0;
    background: none;
    line-height: 1;
  }
  .pill:not(:has(img)) {
    padding-left: 14px;
  }
  .dim {
    color: var(--dim);
  }
  .drop {
    flex-direction: column;
    justify-content: center;
    width: 380px;
    height: 120px;
    color: var(--a);
    font-size: 17px;
  }
  .drop :global(svg) {
    width: 34px;
    height: 34px;
  }
  .notice {
    min-height: 48px;
    padding: 0 8px 0 12px;
  }
  .notice img {
    width: 32px;
    height: 32px;
  }
  .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .text.bad {
    color: var(--bad);
  }
  .open {
    display: grid;
    gap: 12px;
    width: 440px;
    padding: 12px 14px 14px;
  }
  .head,
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .head b {
    flex: 1;
    padding-left: 4px;
    font-size: 19px;
  }
  .head img {
    width: 34px;
    height: 34px;
  }
  .row .btn {
    flex: 1;
  }
  .job {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 5px 12px;
  }
  .job :global(.bar) {
    grid-column: 1 / -1;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .icon:disabled {
    opacity: 0.35;
  }
  .on {
    border-color: var(--a);
    color: var(--a);
  }
  .ring {
    width: 20px;
    height: 20px;
    transform: rotate(-90deg);
    fill: none;
    stroke: var(--track);
    stroke-width: 3;
  }
  .value {
    stroke: var(--a);
    stroke-linecap: round;
  }
</style>
