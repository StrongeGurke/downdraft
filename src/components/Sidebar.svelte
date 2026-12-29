<script lang="ts">
  import { fly } from "svelte/transition";
  import { api } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { accountName, queueName, store, typeName, type View } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";

  const library = [
    ["all", "all"],
    ["active", "active"],
    ["unfinished", "clock"],
    ["completed", "check"],
    ["failed", "alert"],
  ] as const;
  const count = (v: View) => store.all.reduce((n, r) => n + Number(store.matches(r, v)), 0);
  const current = (v: View) => store.view.kind === v.kind && store.view.id === v.id;
  // Only types that occur, otherwise the list would be long and mostly empty.
  const used = $derived(new Set(store.all.map((r) => r.category)));
  const types = $derived([...store.settings.categories.map((c) => c.id), "other"].filter((id) => used.has(id) || current({ kind: "category", id })));
  const clouds = $derived(store.settings.accounts.filter((a) => store.provider(a)?.library));

  // The marker glides to the chosen entry.
  let nav = $state<HTMLElement>()!;
  let marker = $state({ top: 0, shown: false });
  $effect(() => {
    void [store.view, types, clouds, store.queues];
    const el = nav.querySelector<HTMLElement>("[aria-current]");
    const top = el ? el.getBoundingClientRect().top - nav.getBoundingClientRect().top + nav.scrollTop : 0;
    marker = { top, shown: !!el };
  });
</script>

{#snippet entry(v: View, icon: string, label: string)}
  <button class={["entry", current(v) && "current"]} aria-current={current(v) ? "page" : undefined} onclick={() => ((store.view = v), (store.selection = []))}>
    <Icon name={icon} /><span class="label">{label}</span><span class="n">{count(v) || ""}</span>
  </button>
{/snippet}

<nav>
  <div class="scroll" bind:this={nav}>
  <span class={["marker", marker.shown && "shown"]} style:transform="translateY({marker.top}px)"></span>
  <section>
    {#each library as [id, icon] (id)}{@render entry({ kind: "status", id }, icon, t(id))}{/each}
  </section>
  <section>
    <h2><span>{t("queues")}</span><button class="icon small" title={t("newQueue")} aria-label={t("newQueue")} onclick={() => (store.dialog = { kind: "queue", queue: null })}><Icon name="plus" /></button></h2>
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
  {#if clouds.length}
    <section>
      <h2><span>{t("clouds")}</span></h2>
      {#each clouds as a (a.id)}{@render entry({ kind: "cloud", id: a.id }, "cloud", accountName(a))}{/each}
    </section>
  {/if}
  {#if types.length}
    <section>
      <h2><span>{t("types")}</span></h2>
      {#each types as id (id)}{@render entry({ kind: "category", id }, id, typeName(id))}{/each}
    </section>
  {/if}
  </div>
  <div class="end">
    {#if store.update.version && (store.update.ready || store.update.portable)}
      <button class="update" in:fly={{ y: 20, duration: 400 }} onclick={() => (store.update.ready ? store.run(api.installUpdate()) : (store.dialog = { kind: "settings", tab: "about" }))}>
        <Icon name="rotate-cw" /><span class="two"><b>{t("updateReady", store.update.version)}</b><span>{t(store.update.ready ? "updateRestart" : "updatePortable")}</span></span>
      </button>
    {/if}
    <button class="entry" onclick={() => (store.dialog = { kind: "settings" })}><Icon name="gear" /><span class="label">{t("settings")}</span></button>
  </div>
</nav>

<style>
  nav {
    display: flex;
    flex-direction: column;
    width: 224px;
    flex: none;
  }
  .scroll {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 16px;
    min-height: 0;
    padding: 6px 10px 10px;
    overflow: hidden auto;
    scrollbar-gutter: stable;
    padding-right: 0;
  }
  section {
    display: grid;
    gap: 1px;
  }
  h2 {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 28px;
    padding: 0 4px 0 10px;
    font-size: 13.5px;
    font-weight: 500;
    font-style: normal;
    color: var(--dim);
  }
  .marker {
    position: absolute;
    inset: 0 0 auto 10px;
    height: 34px;
    border-radius: 8px;
    background: var(--a-soft);
    opacity: 0;
    transition: transform 0.5s var(--spring), opacity 0.2s;
  }
  .marker::before {
    content: "";
    position: absolute;
    left: 0;
    top: 9px;
    width: 3px;
    height: 16px;
    border-radius: 3px;
    background: var(--a);
  }
  .shown {
    opacity: 1;
  }
  .entry {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-width: 0;
    height: 34px;
    padding: 0 10px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--dim);
    line-height: 1;
    text-align: left;
    transition: background 0.15s, color 0.15s;
  }
  .entry:hover {
    background: var(--hover);
    color: var(--text);
  }
  .current,
  .current:hover {
    background: none;
    color: var(--text);
    font-weight: 640;
  }
  .current > :global(svg) {
    color: var(--a);
  }
  .label {
    flex: 1;
    overflow: hidden;
    line-height: 20px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .n {
    font-size: 13px;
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
    width: 28px;
    height: 28px;
  }
  .small :global(svg) {
    width: 16px;
    height: 16px;
  }
  .off {
    color: var(--a);
  }
  .end {
    display: grid;
    gap: 8px;
    padding: 8px 10px 10px;
  }
  .update {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 10px;
    border: 0;
    border-radius: var(--radius);
    background: var(--a);
    color: var(--on-a);
    text-align: left;
    transition: transform 0.45s var(--spring);
  }
  .update:hover {
    transform: translateY(-2px);
  }
  .two {
    display: grid;
    font-size: 13px;
    line-height: 1.3;
  }
</style>
