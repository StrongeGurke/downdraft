<script lang="ts">
  import { api } from "../../lib/api";
  import { t } from "../../lib/i18n.svelte";
  import { store } from "../../lib/store.svelte";
  import Icon from "../Icon.svelte";

  const repo = "https://github.com/StrongeGurke/downdraft";
  const links = [["sourceCode", ""], ["disclaimer", "/blob/main/DISCLAIMER.md"], ["privacyPolicy", "/blob/main/PRIVACY.md"], ["licenses", "/blob/main/THIRD-PARTY-NOTICES.md"], ["reportProblem", "/issues"]] as const;
  let busy = $state(false);
  let latest = $state(false);
  async function check() {
    busy = true;
    const u = await store.run(api.checkUpdate());
    if (u) store.update = u;
    latest = !!u && !u.version;
    busy = false;
  }
</script>

<div class="cardhead"><b class="big">Downdraft {store.version}</b></div>
<div class="card">
  {#if store.update.ready}
    <div class="cardhead"><Icon name="rotate-cw" /><b>{t("updateReady", store.update.version!)}</b><button type="button" class="btn main" onclick={() => store.run(api.installUpdate())}>{t("updateRestart")}</button></div>
  {:else if store.update.version && store.update.portable}
    <div class="cardhead"><Icon name="info" /><b>{t("updateReady", store.update.version)}</b><button type="button" class="btn" onclick={() => store.run(api.openUrl(`${repo}/releases/latest`))}>{t("openPage")}</button></div>
  {:else}
    <div class="cardhead"><Icon name="refresh-cw" /><b>{t(latest ? "upToDate" : "autoUpdateHint")}</b><button type="button" class="btn" disabled={busy} onclick={check}>{t("checkNow")}</button></div>
  {/if}
</div>
<p>{t("aboutBody")}</p>
<p class="hint">{t("aboutLegal")}</p>
<div class="links">
  {#each links as [key, path] (key)}<button type="button" class="link" onclick={() => store.run(api.openUrl(repo + path))}>{t(key)}</button>{/each}
</div>

<style>
  .big {
    font-size: 22px;
  }
  .card b {
    font-weight: 500;
    white-space: normal;
  }
  .links {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 20px;
  }
</style>
