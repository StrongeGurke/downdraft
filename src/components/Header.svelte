<script lang="ts">
  import { duration, parts, rate } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import Current from "./Current.svelte";
  import Icon from "./Icon.svelte";

  const [value, unit] = $derived(parts(store.speed));
  // The digits widen with the speed, like a gust. Few fixed steps instead of a
  // transition: every new width makes the browser rasterize all glyphs again.
  const stretch = $derived(88 + 8 * Math.round(4 * Math.min(1, Math.log10(1 + store.speed / 2e4) / 3.7)));
</script>

<header>
  <div class="flow"><Current history={store.history} streaks={64} /></div>
  <div class="read">
    <p class="speed" style:font-stretch="{stretch}%"><b>{value}</b> <span>{unit}/s</span></p>
    <p class="sub">
      {#if store.active.length}
        {t("nActive", store.active.length)}{#if store.remaining}<i></i>{t("left", duration(store.remaining))}{/if}
      {:else}
        {t("idle")}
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
  }
  .flow {
    position: absolute;
    inset: 0;
    /* Keeps the readout legible. */
    mask-image: linear-gradient(90deg, transparent 40px, #0003 180px, #000 340px);
  }
  .read,
  .actions {
    position: relative;
  }
  .speed {
    font-size: 46px;
    font-weight: 640;
    line-height: 1;
    letter-spacing: -0.02em;
    white-space: nowrap;
  }
  .speed b {
    font-weight: inherit;
  }
  .speed span {
    font-size: 18px;
    font-weight: 500;
    letter-spacing: 0;
    color: var(--dim);
  }
  .sub {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 8px;
    color: var(--dim);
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
  @container (max-width: 620px) {
    .label {
      display: none;
    }
  }
  .on {
    border-color: var(--a);
    color: var(--a);
  }
</style>
