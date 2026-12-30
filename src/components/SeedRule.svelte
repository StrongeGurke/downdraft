<!-- How long something is shared. -->
<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import type { SeedRule } from "../lib/types";
  let { rule, label, onchange }: { rule: SeedRule; label: string; onchange: (r: SeedRule) => void } = $props();
</script>

<div class="rule">
  <label class="field"><span>{label}</span>
    <select value={rule.mode} onchange={(e) => onchange({ ...rule, mode: e.currentTarget.value as SeedRule["mode"] })}>
      {#each ["never", "ratio", "time", "always"] as const as m (m)}<option value={m}>{t(`seed_${m}`)}</option>{/each}
    </select>
  </label>
  {#if rule.mode === "ratio"}
    <label class="field"><span>{t("seedRatio")}</span><input type="number" min="0.1" max="100" step="0.1" value={rule.ratio} onchange={(e) => onchange({ ...rule, ratio: Math.min(100, Math.max(0.1, e.currentTarget.valueAsNumber || 1)) })} /></label>
  {:else if rule.mode === "time"}
    <label class="field"><span>{t("seedHours")}</span><input type="number" min="1" max="8760" value={rule.hours} onchange={(e) => onchange({ ...rule, hours: Math.min(8760, Math.max(1, Math.round(e.currentTarget.valueAsNumber || 1))) })} /></label>
  {/if}
</div>

<style>
  .rule {
    display: grid;
    grid-template-columns: 1fr 130px;
    gap: 12px;
  }
  .rule > :only-child {
    grid-column: 1 / -1;
  }
</style>
