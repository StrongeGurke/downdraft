<!-- First start: a few questions, each with a sensible answer already chosen. -->
<script lang="ts">
  import { api } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import full from "../mascot/full.webp";
  import { store } from "../lib/store.svelte";
  import { ACCENTS } from "../lib/theme";
  import Accounts from "./settings/Accounts.svelte";
  import CloudFirst from "./CloudFirst.svelte";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import Reputation from "./Reputation.svelte";
  import SeedRule from "./SeedRule.svelte";
  import Toggle from "./Toggle.svelte";
  import VideoTools from "./VideoTools.svelte";

  const s = $derived(store.settings);
  let step = $state(0);
  let torrents = $state(false);
  const steps = ["welcome", "wizBasics", "wizBrowser", "wizP2p", "wizVideo", "wizSafety", "wizDone"] as const;
  const last = steps.length - 1;
  async function browse() {
    const downloadDir = await api.pickFolder(s.downloadDir);
    if (downloadDir) store.change({ downloadDir });
  }
  function done() {
    store.change({ welcomed: true });
    store.dialog = null;
  }
</script>

<Dialog title={t(steps[step])} width={760} onclose={done} onsubmit={() => (step < last ? step++ : done())}>
  <div class="wizard">
    <div class="side" aria-hidden="true">{#if s.mascot}<img src={full} alt="" />{/if}</div>
    <div class="page">
      {#if step === 0}
        <p>{t("welcomeBody")}</p>
        <div class="field"><span id="wl">{t("language")}</span>
          <div class="seg" role="radiogroup" aria-labelledby="wl">{#each [["en", "English"], ["de", "Deutsch"]] as const as [id, name] (id)}<button type="button" role="radio" aria-checked={s.language === id} onclick={() => store.change({ language: id })}>{name}</button>{/each}</div>
        </div>
        <div class="field"><span id="wt">{t("theme")}</span>
          <div class="seg" role="radiogroup" aria-labelledby="wt">{#each ["dark", "light", "system"] as const as v (v)}<button type="button" role="radio" aria-checked={s.theme === v} onclick={() => store.change({ theme: v })}>{t(v)}</button>{/each}</div>
        </div>
        <div class="field"><span id="wa">{t("accent")}</span>
          <div class="dots" role="radiogroup" aria-labelledby="wa">{#each Object.entries(ACCENTS) as [id, hue] (id)}<button type="button" role="radio" aria-label={id} aria-checked={s.accent === id} style:--hue={hue} onclick={() => store.change({ accent: id })}></button>{/each}</div>
        </div>
      {:else if step === 1}
        <div class="field"><span id="wdl">{t("downloadDir")}</span>
          <div class="pick"><input aria-labelledby="wdl" readonly value={s.downloadDir} /><button type="button" class="btn" onclick={browse}>{t("browse")}</button></div>
        </div>
        <div>
          <Toggle label={t("categoryDirs")} hint={t("categoryDirsHint")} checked={s.useCategoryDirs} onchange={(useCategoryDirs) => store.change({ useCategoryDirs })} />
          <Toggle label={t("autostart")} checked={s.autostart} onchange={(autostart) => store.change({ autostart })} />
          <Toggle label={t("tray")} hint={t("trayHint")} checked={s.closeToTray} onchange={(closeToTray) => store.change({ closeToTray })} />
          <Toggle label={t("autoUpdate")} hint={t("autoUpdateHint")} checked={s.autoUpdate} onchange={(autoUpdate) => store.change({ autoUpdate })} />
        </div>
      {:else if step === 2}
        <p>{t("extHint")}</p>
        <div class="two">
          <button type="button" class="btn main" onclick={() => store.run(api.installExtension("firefox"))}><Icon name="puzzle" />{t("extFirefox")}</button>
          <button type="button" class="btn" onclick={() => store.run(api.installExtension("chrome"))}>{t("extChrome")}</button>
        </div>
        <Toggle label={t("confirmBrowser")} hint={t("confirmBrowserHint")} checked={s.confirmBrowser} onchange={(confirmBrowser) => store.change({ confirmBrowser })} />
        <Toggle label={t("clipboard")} checked={s.watchClipboard} onchange={(watchClipboard) => store.change({ watchClipboard })} />
      {:else if step === 3}
        <Toggle label={t("wizUseP2p")} hint={t("consentNeeded")} checked={store.consented || torrents} disabled={store.consented} onchange={async (on) => (torrents = on && (await store.consent()))} />
        {#if store.consented}
          <label class="field"><span>{t("routeP2p")}</span>
            <select value={s.p2pRoute} onchange={(e) => store.change({ p2pRoute: e.currentTarget.value as typeof s.p2pRoute })}>{#each ["direct", "vpn", "proxy", "tor"] as const as r (r)}<option value={r}>{t(`route_${r}`)}</option>{/each}</select>
          </label>
          <p class="hint">{t("vpnHint")}</p>
          <SeedRule label={t("seedAfter")} rule={s.torrent.seed} onchange={(seed) => store.change({ torrent: { ...s.torrent, seed } })} />
        {/if}
        <h3>{t("clouds")}</h3>
        <Accounts />
      {:else if step === 4}
        <p>{t("videosHint")}</p>
        <div class="card"><VideoTools /></div>
        <p class="hint">{t("wizLater")}</p>
      {:else if step === 5}
        <label class="field"><span>{t("scanWhat")}</span>
          <select value={s.scan} onchange={(e) => store.change({ scan: e.currentTarget.value as typeof s.scan })}>{#each ["selected", "all", "off"] as const as v (v)}<option value={v}>{t(`scanmode_${v}`)}</option>{/each}</select>
        </label>
        <p class="hint">{t(store.hasScanner ? "scanHint" : "scanMissing")}</p>
        <h3>VirusTotal</h3>
        <Reputation />
      {:else}
        <p>{t("wizDoneBody")}</p>
        <CloudFirst />
        <p class="hint">{t("wizAgain")}</p>
      {/if}
    </div>
  </div>
  {#snippet footer()}
    <span class="steps" aria-hidden="true">{#each steps as _, i (i)}<i class={{ now: i === step }}></i>{/each}</span>
    {#if step}<button type="button" class="btn" onclick={() => step--}>{t("back")}</button>{:else}<button type="button" class="btn" onclick={done}>{t("skip")}</button>{/if}
    <button class="btn main" data-focus>{t(step < last ? "next" : "letsGo")}</button>
  {/snippet}
</Dialog>

<style>
  .wizard {
    display: grid;
    grid-template-columns: 230px 1fr;
    gap: 24px;
    height: min(430px, calc(100vh - 210px));
  }
  .side {
    position: relative;
    margin: 0 0 -20px -20px;
    overflow: hidden;
  }
  .side img {
    position: absolute;
    left: 50%;
    bottom: 0;
    width: 290px;
    transform: translateX(-50%);
  }
  .page {
    display: grid;
    align-content: start;
    gap: 14px;
    min-width: 0;
    padding: 3px 12px 3px 3px;
    overflow: hidden auto;
    scrollbar-gutter: stable;
  }
  h3 {
    font-size: 16.5px;
  }
  .two {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  .dots {
    display: flex;
    gap: 9px;
    padding: 4px;
  }
  .dots button {
    width: 30px;
    height: 30px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: oklch(var(--al) var(--ac) var(--hue));
  }
  .dots [aria-checked="true"] {
    box-shadow: 0 0 0 3px var(--panel), 0 0 0 5px oklch(var(--al) var(--ac) var(--hue));
  }
  .steps {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 7px;
  }
  .steps i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--track);
  }
  .steps .now {
    background: var(--a);
  }
</style>
