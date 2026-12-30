<!-- Where torrents and Usenet go unless something else is chosen. -->
<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { accountName, store } from "../lib/store.svelte";
  const s = $derived(store.settings);
  const able = $derived(s.accounts.filter((a) => store.provider(a)?.torrents || store.provider(a)?.usenet));
  const value = $derived(s.cloudFirst && able.some((a) => a.id === s.cloudFirst) ? `${s.cloudFirst}|${s.cloudKeep ? 1 : 0}` : "");
</script>

{#if able.length}
  <label class="field"><span>{t("cloudFirst")}</span>
    <select {value} onchange={(e) => { const [cloudFirst, keep] = e.currentTarget.value.split("|"); store.change({ cloudFirst, cloudKeep: keep === "1" }); }}>
      <option value="">{t("thisPc")}</option>
      {#each able as a (a.id)}
        <option value="{a.id}|0">{t("viaCloud", accountName(a))}</option>
        {#if store.provider(a)?.library}<option value="{a.id}|1">{t("onlyCloud", accountName(a))}</option>{/if}
      {/each}
    </select>
  </label>
{/if}
