<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { int, store } from "../../lib/store.svelte";
  import type { Settings } from "../../lib/types";
  import Reputation from "../Reputation.svelte";
  import Toggle from "../Toggle.svelte";
  const s = $derived(store.settings);
  const p = $derived(s.privacy);
  const set = (patch: Partial<Settings["privacy"]>) => store.change({ privacy: { ...p, ...patch } });
</script>

<h3>{t("scanTitle")}</h3>
<label class="field"><span>{t("scanWhat")}</span>
  <select value={s.scan} onchange={(e) => store.change({ scan: e.currentTarget.value as Settings["scan"] })}>
    {#each ["selected", "all", "off"] as const as v (v)}<option value={v}>{t(`scanmode_${v}`)}</option>{/each}
  </select>
</label>
<p class={store.hasScanner ? "hint" : "bad"}>{t(store.hasScanner ? "scanHint" : "scanMissing")}</p>
<Toggle label={t("warnRisky")} hint={t("warnRiskyHint")} checked={p.warnRisky} onchange={(warnRisky) => set({ warnRisky })} />
<h3>VirusTotal</h3>
<Reputation />
<h3>{t("privacyTitle")}</h3>
<Toggle label={t("httpsOnly")} hint={t("httpsOnlyHint")} checked={p.httpsOnly} onchange={(httpsOnly) => set({ httpsOnly })} />
<Toggle label={t("stripTracking")} hint={t("stripTrackingHint")} checked={p.stripTracking} onchange={(stripTracking) => set({ stripTracking })} />
<Toggle label={t("sendReferrer")} hint={t("sendReferrerHint")} checked={p.sendReferrer} onchange={(sendReferrer) => set({ sendReferrer })} />
<Toggle label={t("privateNotifications")} checked={p.privateNotifications} onchange={(privateNotifications) => set({ privateNotifications })} />
<Toggle label={t("clearOnExit")} hint={t("clearOnExitHint")} checked={p.clearOnExit} onchange={(clearOnExit) => set({ clearOnExit })} />
<label class="field"><span>{t("historyDays")}</span><input type="number" min="0" max="3650" value={p.historyDays} onchange={(e) => set({ historyDays: int(e, 0, 3650) })} /></label>
<p class="hint">{t("noTelemetry")}</p>
