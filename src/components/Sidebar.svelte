<script lang="ts">
  import { api } from "../lib/api";
  import { t, type Key } from "../lib/i18n.svelte";
  import { queueName, store, type View } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";

  const library = [
    ["all", "all"],
    ["active", "active"],
    ["unfinished", "clock"],
    ["completed", "check"],
    ["failed", "alert"],
  ] as const;
  const types = $derived([...store.settings.categories.map((c) => c.id), "other"]);
  const count = (v: View) => store.all.reduce((n, r) => n + Number(store.matches(r, v)), 0);
  const current = (v: View) => store.view.kind === v.kind && store.view.id === v.id;
</script>

{#snippet entry(v: View, icon: string, label: string)}
  <button class={["entry", current(v) && "current"]} aria-current={current(v) ? "page" : undefined} onclick={() => ((store.view = v), (store.selection = []))}>
    <Icon name={icon} /><span class="label">{label}</span><span class="n">{count(v) || ""}</span>
  </button>
{/snippet}

<nav>
  <section>
    {#each library as [id, icon] (id)}{@render entry({ kind: "status", id }, icon, t(id))}{/each}
  </section>
  <section>
    <h2>{t("queues")}<button class="icon small" title={t("newQueue")} aria-label={t("newQueue")} onclick={() => (store.dialog = { kind: "queue", queue: null })}><Icon name="plus" /></button></h2>
    {#each store.queues as q (q.id)}
      <div class="queue">
        {@render entry({ kind: "queue", id: q.id }, "queue", queueName(q))}
        <span class="tools">
          <button class="icon small" title={t("editQueue")} aria-label={t("editQueue")} onclick={() => (store.dialog = { kind: "queue", queue: q })}><Icon name="edit" /></button>
          <button class={["icon small", !q.running && "off"]} title={t(q.running ? "stopQueue" : "startQueue")} aria-label={t(q.running ? "stopQueue" : "startQueue")} onclick={() => store.run(api.setQueueRunning(q.id, !q.running))}>
            <Icon name={q.running ? "pause" : "play"} />
          </button>
        </span>
      </div>
    {/each}
  </section>
  <section>
    <h2>{t("types")}</h2>
    {#each types as id (id)}{@render entry({ kind: "category", id }, id, t(id as Key))}{/each}
  </section>
  <button class="entry settings" onclick={() => (store.dialog = { kind: "settings" })}><Icon name="gear" /><span class="label">{t("settings")}</span></button>
</nav>

<style>
  nav {
    display: flex;
    flex-direction: column;
    gap: 16px;
    width: 224px;
    flex: none;
    padding: 6px 10px 10px;
    overflow-y: auto;
  }
  section {
    display: grid;
    gap: 1px;
  }
  h2 {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 26px;
    padding: 0 4px 0 10px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--dim);
  }
  .entry {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-width: 0;
    height: 33px;
    padding: 0 10px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--dim);
    text-align: left;
    transition: background 0.15s, color 0.15s;
  }
  .entry:hover {
    background: var(--hover);
    color: var(--text);
  }
  .current,
  .current:hover {
    background: var(--a-soft);
    color: var(--text);
    font-weight: 600;
  }
  .current > :global(svg) {
    color: var(--a);
  }
  .label {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .n {
    font-size: 12px;
    font-weight: 500;
    color: var(--dim);
  }
  .queue {
    position: relative;
  }
  .tools {
    position: absolute;
    right: 4px;
    top: 3px;
    display: flex;
    border-radius: 7px;
    background: var(--raised);
    opacity: 0;
    transition: opacity 0.15s;
  }
  .queue:hover .tools,
  .queue:focus-within .tools {
    opacity: 1;
  }
  .small {
    width: 27px;
    height: 27px;
  }
  .small :global(svg) {
    width: 15px;
    height: 15px;
  }
  .off {
    color: var(--a);
  }
  .settings {
    margin-top: auto;
    flex: none;
  }
</style>
