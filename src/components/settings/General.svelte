<script lang="ts">
  import { api } from "../../lib/api";
  import { t } from "../../lib/i18n.svelte";
  import { store } from "../../lib/store.svelte";
  import Toggle from "../Toggle.svelte";
  const s = $derived(store.settings);
  const set = (patch: Partial<typeof s>) => store.change(patch);
  async function browse() {
    const downloadDir = await api.pickFolder(s.downloadDir);
    if (downloadDir) set({ downloadDir });
  }
</script>

<div class="field">
  <span id="dl">{t("downloadDir")}</span>
  <div class="pick"><input aria-labelledby="dl" value={s.downloadDir} onchange={(e) => set({ downloadDir: e.currentTarget.value })} spellcheck="false" /><button type="button" class="btn" onclick={browse}>{t("browse")}</button></div>
</div>
<Toggle label={t("categoryDirs")} hint={t("categoryDirsHint")} checked={s.useCategoryDirs} onchange={(useCategoryDirs) => set({ useCategoryDirs })} />
<label class="field"><span>{t("language")}</span>
  <select value={s.language} onchange={(e) => set({ language: e.currentTarget.value as typeof s.language })}><option value="en">English</option><option value="de">Deutsch</option></select>
</label>
<Toggle label={t("clipboard")} checked={s.watchClipboard} onchange={(watchClipboard) => set({ watchClipboard })} />
<Toggle label={t("notifications")} checked={s.notifications} onchange={(notifications) => set({ notifications })} />
<Toggle label={t("tray")} hint={t("trayHint")} checked={s.closeToTray} onchange={(closeToTray) => set({ closeToTray })} />
<Toggle label={t("autostart")} checked={s.autostart} onchange={(autostart) => set({ autostart })} />
<button type="button" class="btn" onclick={() => (store.dialog = { kind: "welcome" })}>{t("setupAgain")}</button>
<Toggle label={t("autoUpdate")} hint={t("autoUpdateHint")} checked={s.autoUpdate} onchange={(autoUpdate) => set({ autoUpdate })} />
