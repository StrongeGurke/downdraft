<!-- A second opinion with the user's own free VirusTotal key. -->
<script lang="ts">
  import { api } from "../lib/api";
  import { errorText, t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import type { Settings } from "../lib/types";
  import Icon from "./Icon.svelte";
  const has = $derived(store.secrets.includes("service:virustotal"));
  let result = $state<{ ok: boolean; text: string } | null>(null);
  async function key(e: Event & { currentTarget: HTMLInputElement }) {
    const value = e.currentTarget.value.trim();
    e.currentTarget.value = "";
    if (!value || !(await store.setSecret("service:virustotal", value))) return;
    try {
      await api.checkReputationKey();
      result = { ok: true, text: t("works") };
      if (store.settings.reputation === "off") store.change({ reputation: "lookup" });
    } catch (x) {
      result = { ok: false, text: errorText(x) };
    }
  }
</script>

<div class="field">
  <span id="vt">{t("vtKey")}</span>
  <div class="pick">
    <input type="password" autocomplete="off" aria-labelledby="vt" placeholder={has ? "••••••••••••" : t("pasteKey")} onchange={key} />
    <button type="button" class="btn" onclick={() => store.run(api.openUrl("https://www.virustotal.com/gui/my-apikey"))}><Icon name="external-link" />{t("getKey")}</button>
  </div>
</div>
{#if result}<p class={result.ok ? "good" : "bad"}>{result.text}</p>{/if}
<label class="field"><span>{t("vtWhat")}</span>
  <select disabled={!has} value={has ? store.settings.reputation : "off"} onchange={(e) => store.change({ reputation: e.currentTarget.value as Settings["reputation"] })}>
    {#each ["off", "lookup", "upload"] as const as m (m)}<option value={m}>{t(`vt_${m}`)}</option>{/each}
  </select>
</label>
<p class="hint">{t(store.settings.reputation === "upload" ? "vtUploadHint" : "vtHint")}</p>
