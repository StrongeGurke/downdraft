<!-- What is being loaded in plain numbers, with one bar per second. -->
<script lang="ts">
  import { api } from "../lib/api";
  import { duration, parts, rate, size } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { accountName, queueName, store, typeName } from "../lib/store.svelte";
  import Graph from "./Graph.svelte";
  import Icon from "./Icon.svelte";
  import Mascot from "./Mascot.svelte";

  let { search = $bindable() }: { search?: HTMLInputElement } = $props();
  const title = $derived.by(() => {
    const v = store.view;
    if (v.kind === "queue") return queueName(store.queues.find((q) => q.id === v.id) ?? store.queues[0]);
    if (v.kind === "category") return typeName(v.id);
    if (v.kind === "cloud") return accountName(store.settings.accounts.find((a) => a.id === v.id)!);
    return t(v.id as "all");
  });
  const done = $derived(store.all.filter((r) => r.status === "completed" && !r.seeding).map((r) => r.id));
  const [value, unit] = $derived(parts(store.now.speed));
  const routes = $derived([...new Set(store.active.map((r) => r.route ?? (r.kind === "torrent" || r.kind === "usenet" ? store.settings.p2pRoute : store.settings.route)))].filter((r) => r !== "direct"));
  const left = $derived(store.active.reduce((s, r) => s + Math.max(0, (r.total ?? r.downloaded) - r.downloaded), 0));
</script>

<header>
  <div class="tools">
    <h1>{title}</h1>
    <div class="search"><Icon name="search" /><input bind:this={search} bind:value={store.query} placeholder={t("search")} aria-label={t("search")} spellcheck="false" /></div>
    {#if done.length}<button class="icon" title={t("clearDone")} aria-label={t("clearDone")} onclick={() => store.run(api.remove(done, false))}><Icon name="check" /></button>{/if}
    <button class="btn main" title={t("add")} onclick={() => store.openAdd()}><Icon name="plus" /><span class="label">{t("add")}</span></button>
  </div>
  <div class="board">
    <div class="speed">
      <span class="dim">{t("network")}</span>
      <p><b>{value}</b> {unit}/s</p>
      {#if routes.length}<div class="routes">{#each routes as r (r)}<span class="chip">{t(`route_${r}`)}</span>{/each}</div>{/if}
    </div>
    <dl>
      <dt>{t("peak")}</dt><dd>{rate(store.peak)}</dd>
      <dt><i></i>{t("diskSpeed")}</dt><dd>{rate(store.now.disk)}</dd>
      <dt>{t("remaining")}</dt><dd>{store.remaining ? duration(store.remaining) : left ? size(left) : "–"}</dd>
      <dt>{t("uploadSpeed")}</dt><dd>{rate(store.now.up)}</dd>
    </dl>
    <div class="graph"><Graph bars={store.history} line={store.disk} theme={store.settings.theme + store.settings.accent} /></div>
    {#if store.settings.mascot && store.all.length}<div class="girl"><Mascot width={94} asleep={!store.active.length} /></div>{/if}
  </div>
</header>

<style>
  header {
    flex: none;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 14px 20px 10px;
  }
  h1 {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-size: 22px;
    font-weight: 660;
    line-height: 34px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .search {
    position: relative;
    width: min(260px, 32%);
    color: var(--dim);
  }
  .search :global(svg) {
    position: absolute;
    left: 10px;
    top: 9px;
    width: 16px;
    height: 16px;
  }
  .search input {
    padding-left: 34px;
    color: var(--text);
  }
  .board {
    position: relative;
    display: flex;
    align-items: stretch;
    gap: 26px;
    height: 118px;
    padding: 0 20px;
    border-bottom: 1px solid var(--line);
  }
  .speed {
    display: grid;
    align-content: center;
    gap: 2px;
    min-width: 158px;
    flex: none;
    white-space: nowrap;
  }
  .speed p {
    color: var(--dim);
    font-size: 17px;
    line-height: 1.1;
  }
  .speed b {
    color: var(--text);
    font-size: 38px;
    font-weight: 640;
    letter-spacing: -0.01em;
  }
  .routes {
    display: flex;
    gap: 6px;
    margin-top: 4px;
  }
  .dim,
  dt {
    color: var(--dim);
    font-size: 13.5px;
  }
  dl {
    display: grid;
    grid-template-columns: auto auto;
    align-content: center;
    align-items: baseline;
    gap: 3px 16px;
    margin: 0;
    flex: none;
    white-space: nowrap;
  }
  dd {
    min-width: 76px;
    margin: 0;
    text-align: right;
  }
  dt i {
    display: inline-block;
    width: 9px;
    height: 3px;
    margin-right: 6px;
    border-radius: 2px;
    background: var(--gold);
    vertical-align: middle;
  }
  .graph {
    flex: 1;
    min-width: 0;
    padding-top: 18px;
  }
  .girl {
    align-self: flex-end;
    z-index: 1;
    flex: none;
    margin: 0 -14px 0 -8px;
  }
  @container (max-width: 760px) {
    .girl {
      display: none;
    }
  }
  @container (max-width: 640px) {
    .label,
    dl {
      display: none;
    }
    .tools .btn {
      padding: 0 8px;
    }
  }
</style>
