<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { store } from "../../lib/store.svelte";
  import { ACCENTS } from "../../lib/theme";
  import Toggle from "../Toggle.svelte";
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
    {#each Object.entries(ACCENTS) as [id, hue] (id)}<button type="button" class="dot" role="radio" aria-label={id} aria-checked={s.accent === id} style:--hue={hue} onclick={() => store.change({ accent: id })}></button>{/each}
  </div>
</div>
<Toggle label={t("islandMoves")} hint={t("effectsHint")} checked={s.effects !== "off"} onchange={(on) => store.change({ effects: on ? "full" : "off" })} />
<Toggle label={t("mascot")} hint={t("mascotHint")} checked={s.mascot} onchange={(mascot) => store.change({ mascot })} />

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
  }
  .dot {
    width: 30px;
    padding: 0;
    background: oklch(var(--al) var(--ac) var(--hue));
  }
  .accents [aria-checked="true"] {
    box-shadow: 0 0 0 2px var(--panel), 0 0 0 4px var(--text);
  }
</style>
