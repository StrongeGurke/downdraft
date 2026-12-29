<script lang="ts">
  import { api } from "../../lib/api";
  import { t } from "../../lib/i18n.svelte";
  import { store } from "../../lib/store.svelte";
  import Icon from "../Icon.svelte";
  import Toggle from "../Toggle.svelte";
  const s = $derived(store.settings);
</script>

<Toggle label={t("integration")} hint={t("integrationHint")} checked={s.browserIntegration} onchange={(browserIntegration) => store.change({ browserIntegration })} />
<Toggle label={t("confirmBrowser")} hint={t("confirmBrowserHint")} checked={s.confirmBrowser} onchange={(confirmBrowser) => store.change({ confirmBrowser })} />
<div class="buttons">
  <button type="button" class="btn main" onclick={() => store.run(api.installExtension("firefox"))}><Icon name="puzzle" />{t("extFirefox")}</button>
  <button type="button" class="btn" onclick={() => store.run(api.installExtension("chrome"))}><Icon name="puzzle" />{t("extChrome")}</button>
</div>
<p class="hint">{t("extHint")}</p>

<style>
  .buttons {
    display: flex;
    gap: 8px;
  }
</style>
