<!-- The whole setup: everything here already has a sensible value. -->
<script lang="ts">
  import { api } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import Toggle from "./Toggle.svelte";

  const s = $derived(store.settings);
  async function browse() {
    const downloadDir = await api.pickFolder(s.downloadDir);
    if (downloadDir) store.change({ downloadDir });
  }
  function done() {
    store.change({ welcomed: true });
    store.dialog = null;
  }
</script>

<Dialog title={t("welcome")} width={500} onclose={done} onsubmit={done}>
  <p class="hint">{t("welcomeBody")}</p>
  <div class="langs" role="radiogroup" aria-label={t("language")}>
    {#each [["en", "English"], ["de", "Deutsch"]] as const as [id, name] (id)}
      <button type="button" class="btn" role="radio" aria-checked={s.language === id} onclick={() => store.change({ language: id })}>{name}</button>
    {/each}
  </div>
  <div class="field">
    <span id="wdl">{t("downloadDir")}</span>
    <div class="pick"><input aria-labelledby="wdl" readonly value={s.downloadDir} /><button type="button" class="btn" onclick={browse}>{t("browse")}</button></div>
  </div>
  <div>
    <Toggle label={t("autostart")} checked={s.autostart} onchange={(autostart) => store.change({ autostart })} />
    <Toggle label={t("autoUpdate")} checked={s.autoUpdate} onchange={(autoUpdate) => store.change({ autoUpdate })} />
  </div>
  <button type="button" class="btn" onclick={() => store.run(api.installExtension("firefox"))}><Icon name="puzzle" />{t("extFirefox")}</button>
  {#snippet footer()}<button class="btn main" data-focus>{t("letsGo")}</button>{/snippet}
</Dialog>

<style>
  .langs {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  [aria-checked="true"] {
    border-color: var(--a);
    background: var(--a-soft);
  }
</style>
