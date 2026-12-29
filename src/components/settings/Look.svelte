<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { store } from "../../lib/store.svelte";
  import { ACCENTS } from "../../lib/theme";
  const s = $derived(store.settings);
</script>

<label class="field"><span>{t("theme")}</span>
  <select value={s.theme} onchange={(e) => store.change({ theme: e.currentTarget.value as typeof s.theme })}>
    {#each ["dark", "light", "system"] as const as v (v)}<option value={v}>{t(v)}</option>{/each}
  </select>
</label>
<div class="field">
  <span>{t("accent")}</span>
  <div class="accents" role="radiogroup" aria-label={t("accent")}>
    <button type="button" class="follow" role="radio" aria-checked={!(s.accent in ACCENTS)} onclick={() => store.change({ accent: "current" })}>{t("accentCurrent")}</button>
    {#each Object.entries(ACCENTS) as [id, hue] (id)}<button type="button" class="dot" role="radio" aria-label={id} aria-checked={s.accent === id} style:--hue={hue} onclick={() => store.change({ accent: id })}></button>{/each}
  </div>
</div>
<label class="field"><span>{t("effects")}</span>
  <select value={s.effects} onchange={(e) => store.change({ effects: e.currentTarget.value as typeof s.effects })}>
    {#each ["full", "reduced", "off"] as const as v (v)}<option value={v}>{t(`effects_${v}`)}</option>{/each}
  </select>
</label>
<p class="hint">{t("effectsHint")}</p>

<style>
  .accents {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 4px;
  }
  .accents button {
    height: 30px;
    border: 0;
    border-radius: 99px;
    transition: box-shadow 0.2s, transform 0.45s var(--spring);
  }
  .accents button:hover {
    transform: scale(1.08);
  }
  .dot {
    width: 30px;
    padding: 0;
    background: oklch(var(--al) var(--ac) var(--hue));
  }
  .follow {
    padding: 0 14px;
    background: linear-gradient(90deg in oklch, oklch(var(--al) var(--ac) 235), oklch(var(--al) var(--ac) 40));
    color: var(--on-a);
    font-weight: 600;
    line-height: 1;
  }
  .accents [aria-checked="true"] {
    box-shadow: 0 0 0 2px var(--panel), 0 0 0 4px var(--text);
  }
</style>
