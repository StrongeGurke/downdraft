<script lang="ts">
  import { rate } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import { int, store } from "../../lib/store.svelte";
  import Toggle from "../Toggle.svelte";
  const s = $derived(store.settings);
</script>

<label class="field"><span>{t("maxActive")}</span><input type="number" min="1" max="32" value={s.maxActive} onchange={(e) => store.change({ maxActive: int(e, 1, 32) })} /></label>
<label class="field"><span>{t("connectionsPer")}: {s.connections}</span><input type="range" min="1" max="32" value={s.connections} onchange={(e) => store.change({ connections: int(e, 1, 32) })} /></label>
<label class="field"><span>{t("retries")}</span><input type="number" min="0" max="100" value={s.retries} onchange={(e) => store.change({ retries: int(e, 0, 100) })} /></label>
<Toggle label={s.limitEnabled ? t("limitOn", rate(s.speedLimit)) : t("limit")} checked={s.limitEnabled} onchange={(limitEnabled) => store.change({ limitEnabled })} />
<label class="field"><span>{t("limitValue")}</span>
  <input type="number" min="0.1" step="0.1" value={+(s.speedLimit / 1048576).toFixed(2)} onchange={(e) => store.change({ speedLimit: Math.round(Math.max(0.01, e.currentTarget.valueAsNumber || 1) * 1048576) })} />
</label>
