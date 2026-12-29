<!-- Every file type can have rules of its own. -->
<script lang="ts">
  import { api } from "../../lib/api";
  import { t } from "../../lib/i18n.svelte";
  import { int, queueName, store, typeName } from "../../lib/store.svelte";
  import type { Category, Route } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import Toggle from "../Toggle.svelte";

  let open = $state<string | null>(null);
  const list = $derived(store.settings.categories);
  const change = (id: string, patch: Partial<Category>) => store.change({ categories: list.map((c) => (c.id === id ? { ...c, ...patch } : c)) });
  const builtIn = (c: Category) => !c.id.startsWith("own-");
  const words = (text: string) => [...new Set(text.toLowerCase().split(/[\s,;.]+/).filter(Boolean))];
  /** An ending belongs to exactly one type. */
  function endings(id: string, text: string) {
    const extensions = words(text);
    store.change({ categories: list.map((c) => (c.id === id ? { ...c, extensions } : { ...c, extensions: c.extensions.filter((e) => !extensions.includes(e)) })) });
  }
  async function create() {
    const id = `own-${crypto.randomUUID().slice(0, 8)}`;
    const blank: Category = { id, name: t("newType"), extensions: [], dir: t("newType"), ownDir: false, connections: null, speedLimit: 0, queue: null, route: null, scan: true, after: "none", browser: "default", upload: null };
    await store.change({ categories: [...list, blank] });
    open = id;
  }
  async function browse(c: Category) {
    const dir = await api.pickFolder(store.settings.downloadDir);
    if (dir) change(c.id, { dir, ownDir: true });
  }
</script>

<p class="hint">{t("typesHint")}</p>
<div class="types">
  {#each list as c (c.id)}
    <div class={["type", open === c.id && "open"]}>
      <button type="button" class="top" aria-expanded={open === c.id} onclick={() => (open = open === c.id ? null : c.id)}>
        <Icon name={c.id} /><b>{typeName(c.id)}</b><small>{c.extensions.slice(0, 7).join(", ")}{c.extensions.length > 7 ? " …" : ""}</small>
      </button>
      {#if open === c.id}
        <div class="grid rules">
          {#if !builtIn(c)}<label class="field wide"><span>{t("name")}</span><input value={c.name} maxlength="40" onchange={(e) => e.currentTarget.value.trim() && change(c.id, { name: e.currentTarget.value.trim() })} /></label>{/if}
          <label class="field wide"><span>{t("endings")}</span><input value={c.extensions.join(" ")} spellcheck="false" onchange={(e) => endings(c.id, e.currentTarget.value)} /></label>
          <div class="field wide">
            <span id="f-{c.id}">{t("folder")}</span>
            <div class="pick"><input aria-labelledby="f-{c.id}" value={c.dir} spellcheck="false" onchange={(e) => change(c.id, { dir: e.currentTarget.value })} /><button type="button" class="btn" onclick={() => browse(c)}>{t("browse")}</button></div>
          </div>
          <div class="wide">
            <Toggle label={t("ownDir")} checked={c.ownDir || store.settings.useCategoryDirs} disabled={store.settings.useCategoryDirs} onchange={(ownDir) => change(c.id, { ownDir })} />
            <Toggle label={t("scanType")} checked={c.scan || store.settings.scan === "all"} disabled={store.settings.scan !== "selected"} onchange={(scan) => change(c.id, { scan })} />
          </div>
          <label class="field"><span>{t("after")}</span>
            <select value={c.after} onchange={(e) => change(c.id, { after: e.currentTarget.value as Category["after"] })}>{#each ["none", "open", "reveal", "extract"] as const as v (v)}<option value={v}>{t(`after_${v}`)}</option>{/each}</select>
          </label>
          <label class="field"><span>{t("browserRule")}</span>
            <select value={c.browser} onchange={(e) => change(c.id, { browser: e.currentTarget.value as Category["browser"] })}>{#each ["default", "ask", "start", "ignore"] as const as v (v)}<option value={v}>{t(`browser_${v}`)}</option>{/each}</select>
          </label>
          <label class="field"><span>{t("queue")}</span>
            <select value={c.queue ?? ""} onchange={(e) => change(c.id, { queue: e.currentTarget.value || null })}><option value="">{t("defaultValue")}</option>{#each store.queues as q (q.id)}<option value={q.id}>{queueName(q)}</option>{/each}</select>
          </label>
          <label class="field"><span>{t("route")}</span>
            <select value={c.route ?? ""} onchange={(e) => change(c.id, { route: (e.currentTarget.value || null) as Route | null })}><option value="">{t("defaultValue")}</option>{#each ["direct", "vpn", "proxy", "tor"] as const as r (r)}<option value={r}>{t(`route_${r}`)}</option>{/each}</select>
          </label>
          <label class="field"><span>{t("connections")}</span><input type="number" min="1" max="32" value={c.connections} placeholder={String(store.settings.connections)} onchange={(e) => change(c.id, { connections: e.currentTarget.value ? int(e, 1, 32) : null })} /></label>
          <label class="field"><span>{t("speedLimitItem")}</span><input type="number" min="0" value={Math.round(c.speedLimit / 1024)} onchange={(e) => change(c.id, { speedLimit: int(e, 0, 1e7) * 1024 })} /></label>
          <label class="field wide"><span>{t("copyToLabel")}</span>
            <select value={c.upload ?? ""} disabled={!store.settings.destinations.length} onchange={(e) => change(c.id, { upload: e.currentTarget.value || null })}><option value="">{t("nowhere")}</option>{#each store.settings.destinations as d (d.id)}<option value={d.id}>{d.name}</option>{/each}</select>
          </label>
          {#if !builtIn(c)}<button type="button" class="btn danger" onclick={() => store.change({ categories: list.filter((x) => x.id !== c.id) })}><Icon name="trash-2" />{t("deleteType")}</button>{/if}
        </div>
      {/if}
    </div>
  {/each}
</div>
<button type="button" class="btn" onclick={create}><Icon name="plus" />{t("newType")}</button>

<style>
  .types {
    display: grid;
    gap: 2px;
  }
  .type {
    border-radius: var(--radius);
    transition: background 0.2s;
  }
  .open {
    background: color-mix(in oklab, var(--panel), var(--raised) 45%);
  }
  .top {
    display: flex;
    align-items: center;
    gap: 11px;
    width: 100%;
    height: 40px;
    padding: 0 12px;
    border: 0;
    border-radius: var(--radius);
    background: none;
    line-height: 1;
    text-align: left;
  }
  .top:hover {
    background: var(--hover);
  }
  .top :global(svg) {
    color: var(--a);
  }
  .top b {
    width: 112px;
    font-weight: 600;
  }
  .top small {
    flex: 1;
    overflow: hidden;
    color: var(--dim);
    font-size: 13px;
    line-height: 1.3;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .rules {
    padding: 6px 12px 14px;
  }
</style>
