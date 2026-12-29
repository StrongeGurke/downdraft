<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "../lib/api";
  import { locale, t } from "../lib/i18n.svelte";
  import { queueName, store } from "../lib/store.svelte";
  import type { Queue } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import Toggle from "./Toggle.svelte";

  let { queue }: { queue: Queue | null } = $props();
  const isNew = untrack(() => !queue);
  let q = $state<Queue>(
    untrack(() =>
      queue
        ? { ...($state.snapshot(queue) as Queue), name: queueName(queue) }
        : { id: crypto.randomUUID(), name: "", running: true, maxActive: 2, onFinish: "none", schedule: { enabled: false, start: "01:00", stop: "07:00", days: Array(7).fill(true) } },
    ),
  );
  // 2024-01-01 was a Monday.
  const days = $derived(Array.from({ length: 7 }, (_, i) => new Intl.DateTimeFormat(locale.lang, { weekday: "short" }).format(new Date(2024, 0, i + 1))));
  const close = () => (store.dialog = null);

  async function save() {
    if (!q.name.trim()) return;
    await store.run(api.saveQueue($state.snapshot(q) as Queue));
    close();
  }
</script>

<Dialog title={t(isNew ? "newQueue" : "editQueue")} width={440} onclose={close} onsubmit={save}>
  {#if q.id !== "main"}<label class="field"><span>{t("name")}</span><input data-focus required maxlength="40" bind:value={q.name} /></label>{/if}
  <label class="field"><span>{t("parallel")}</span><input type="number" min="1" max="32" required bind:value={q.maxActive} /></label>
  <label class="field"><span>{t("whenDone")}</span>
    <select bind:value={q.onFinish}>
      <option value="none">{t("actNone")}</option><option value="exit">{t("actExit")}</option><option value="sleep">{t("actSleep")}</option><option value="shutdown">{t("actShutdown")}</option>
    </select>
  </label>
  <Toggle label={t("schedule")} checked={q.schedule.enabled} onchange={(on) => (q.schedule.enabled = on)} />
  {#if q.schedule.enabled}
    <div class="times">
      <label class="field"><span>{t("from")}</span><input type="time" required bind:value={q.schedule.start} /></label>
      <label class="field"><span>{t("until")}</span><input type="time" value={q.schedule.stop ?? ""} onchange={(e) => (q.schedule.stop = e.currentTarget.value || null)} /></label>
    </div>
    <div class="days" role="group" aria-label={t("days")}>
      {#each days as d, i (i)}
        <button type="button" class={{ on: q.schedule.days[i] }} aria-pressed={q.schedule.days[i]} onclick={() => (q.schedule.days[i] = !q.schedule.days[i])}>{d}</button>
      {/each}
    </div>
  {/if}
  {#snippet footer()}
    {#if !isNew && q.id !== "main"}<button type="button" class="btn danger" onclick={() => (store.run(api.removeQueue(q.id)), close())}>{t("deleteQueue")}</button>{/if}
    <button class="btn main">{t("save")}</button>
  {/snippet}
</Dialog>

<style>
  .times {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
  }
  .days {
    display: flex;
    gap: 5px;
  }
  .days button {
    flex: 1;
    height: 34px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: none;
    color: var(--dim);
    transition: background 0.2s, color 0.2s;
  }
  .days .on {
    border-color: transparent;
    background: var(--a);
    color: var(--on-a);
    font-weight: 640;
  }
</style>
