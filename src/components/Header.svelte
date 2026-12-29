<script lang="ts">
  import { untrack } from "svelte";
  import { duration, parts, rate } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import Current from "./Current.svelte";
  import Digits from "./Digits.svelte";
  import Icon from "./Icon.svelte";

  // A new value every second leaves the digits time to come to rest.
  let shown = $state(0);
  const running = $derived(store.speed > 0);
  $effect(() => {
    const show = () => (shown = untrack(() => store.speed));
    show();
    if (!running) return;
    const timer = setInterval(show, 1000);
    return () => clearInterval(timer);
  });
  const [value, unit] = $derived(parts(shown));
  let width = $state(340);
  const routes = $derived([...new Set(store.active.map((r) => r.route ?? (r.kind === "torrent" || r.kind === "usenet" ? store.settings.p2pRoute : store.settings.route)))].filter((r) => r !== "direct"));

  // A soft light follows the pointer; it is only ever moved, never repainted.
  let glow = $state<HTMLElement>();
  function follow(e: PointerEvent) {
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    if (glow) glow.style.transform = `translate(${e.clientX - box.left - 180}px, ${e.clientY - box.top - 180}px)`;
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<header onpointermove={follow}>
  <div class="glow decor" bind:this={glow}></div>
  <div class="flow" style:--read="{width}px"><Current history={store.history} streaks={64} /></div>
  <div class="read" bind:clientWidth={width}>
    <p class="speed"><Digits {value} /><span class="unit">{unit}/s</span></p>
    <p class="sub">
      {#if store.active.length}
        <span>{t("nActive", store.active.length)}</span>
        {#if store.remaining}<i></i><span>{t("left", duration(store.remaining))}</span>{/if}
        {#if store.uploadSpeed}<i></i><span>{t("uploads", rate(store.uploadSpeed))}</span>{/if}
        {#each routes as r (r)}<span class="chip">{t(`route_${r}`)}</span>{/each}
      {:else}
        <span>{t("idle")}</span>
      {/if}
    </p>
  </div>
  <div class="actions">
    <button
      class={["btn", store.settings.limitEnabled && "on"]}
      aria-pressed={store.settings.limitEnabled}
      title={t("limit")}
      onclick={() => store.change({ limitEnabled: !store.settings.limitEnabled })}
    >
      <Icon name="gauge" /><span class="label">{store.settings.limitEnabled ? t("limitOn", rate(store.settings.speedLimit)) : t("limitOff")}</span>
    </button>
    <button class="btn main" title={t("add")} onclick={() => store.openAdd()}><Icon name="plus" /><span class="label">{t("add")}</span></button>
  </div>
</header>

<style>
  header {
    position: relative;
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 16px;
    height: 148px;
    padding: 18px 20px;
    border-bottom: 1px solid var(--line);
    flex: none;
    overflow: hidden;
  }
  .glow {
    position: absolute;
    left: 0;
    top: 0;
    width: 360px;
    height: 360px;
    border-radius: 50%;
    background: radial-gradient(closest-side, var(--a-soft), transparent);
    opacity: 0;
    transition: opacity 0.5s;
    pointer-events: none;
    will-change: transform;
  }
  header:hover .glow {
    opacity: 1;
  }
  .flow {
    position: absolute;
    inset: 0;
    /* Keeps the readout legible. */
    mask-image: linear-gradient(90deg, transparent calc(var(--read) + 24px), #000 calc(var(--read) + 170px));
  }
  .read,
  .actions {
    position: relative;
  }
  .speed {
    display: flex;
    align-items: baseline;
    gap: 9px;
    font-size: 48px;
    font-weight: 600;
    line-height: 1;
    letter-spacing: -0.015em;
    white-space: nowrap;
  }
  .unit {
    font-size: 19px;
    font-weight: 450;
    letter-spacing: 0;
    color: var(--dim);
  }
  .sub {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 22px;
    margin-top: 9px;
    color: var(--dim);
    white-space: nowrap;
  }
  .sub i {
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: currentColor;
  }
  .actions {
    display: flex;
    gap: 8px;
  }
  @container (max-width: 640px) {
    .label {
      display: none;
    }
    .btn {
      padding: 0 8px;
    }
  }
  .on {
    border-color: var(--a);
    color: var(--a);
  }
</style>
