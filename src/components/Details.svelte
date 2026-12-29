<script lang="ts">
  import { api } from "../lib/api";
  import { date, duration, host, percent, rate, size } from "../lib/format";
  import { errorText, t } from "../lib/i18n.svelte";
  import { queueName, store } from "../lib/store.svelte";
  import Bar from "./Bar.svelte";
  import Current from "./Current.svelte";
  import Icon from "./Icon.svelte";

  const r = $derived(store.selected.at(-1));
  const queue = $derived(store.queues.find((q) => q.id === r?.queue));
  const history = $derived((r && store.histories[r.id]) || []);
  const facts = $derived.by(() => {
    if (!r) return [];
    const left = r.total && r.speed ? duration((r.total - r.downloaded) / r.speed) : null;
    return [
      [t("status"), r.status === "active" ? rate(r.speed) : t(r.status)],
      [t("progress"), r.total ? `${percent(r.downloaded, r.total)}${left ? `, ${t("left", left)}` : ""}` : size(r.downloaded)],
      [t("size"), r.total ? size(r.total) : t("unknownSize")],
      [t("connections"), r.status === "active" ? String(r.activeConnections) : String(r.connections ?? t("defaultValue"))],
      [t("resumable"), r.resumable === null ? "–" : t(r.resumable ? "yes" : "no")],
      [t("queue"), queue ? queueName(queue) : "–"],
      [t("source"), host(r.url)],
      [t("folder"), r.dir],
      [t("added"), date(r.addedAt)],
      ...(r.completedAt ? [[t("finishedAt"), date(r.completedAt)]] : []),
    ];
  });

  const kb = (n: number) => Math.round(n / 1024);
  const configure = (limit: number, connections: number | null) => store.run(api.configure(r!.id, Math.max(0, Math.round(limit || 0)) * 1024, connections));
</script>

<aside class={{ open: store.details && r }} inert={!(store.details && r)}>
  {#if r}
    <div class="inner">
      <div class="head">
        <h2>{r.fileName}</h2>
        <button class="icon" title={t("close")} aria-label={t("close")} onclick={() => (store.details = false)}><Icon name="x" /></button>
      </div>
      {#if r.status === "active"}<div class="graph"><Current {history} /></div>{/if}
      {#if r.status !== "completed"}<Bar row={r} height={14} />{/if}
      {#if r.error}<p class="error">{errorText(r.error)}</p>{/if}
      <dl>
        {#each facts as [label, value] (label)}<dt>{label}</dt><dd title={value}>{value}</dd>{/each}
      </dl>
      {#if r.status !== "completed"}
        <div class="tune">
          <label class="field"><span>{t("speedLimitItem")}</span><input type="number" min="0" value={kb(r.speedLimit)} onchange={(e) => configure(e.currentTarget.valueAsNumber, r.connections)} /></label>
          <label class="field"><span>{t("connections")}</span>
            <input type="number" min="1" max="32" placeholder={String(store.settings.connections)} value={r.connections} onchange={(e) => configure(kb(r.speedLimit), e.currentTarget.valueAsNumber || null)} />
          </label>
        </div>
      {/if}
    </div>
  {/if}
</aside>

<style>
  aside {
    width: 0;
    flex: none;
    overflow: hidden;
    border-left: 0 solid var(--line);
    background: var(--panel);
    transition: width 0.4s var(--ease);
  }
  .open {
    width: 312px;
    border-left-width: 1px;
  }
  @media (max-width: 960px) {
    aside {
      position: absolute;
      inset: 0 0 0 auto;
      z-index: 5;
    }
    .open {
      box-shadow: var(--shadow);
    }
  }
  .inner {
    display: grid;
    align-content: start;
    gap: 14px;
    width: 311px;
    height: 100%;
    padding: 14px 16px;
    overflow-y: auto;
  }
  .head {
    display: flex;
    align-items: start;
    gap: 8px;
  }
  h2 {
    flex: 1;
    padding-top: 5px;
    font-size: 15px;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .graph {
    height: 84px;
    margin: 0 -16px;
  }
  .error {
    color: var(--bad);
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 7px 14px;
    margin: 0;
  }
  dt {
    color: var(--dim);
  }
  dd {
    margin: 0;
    overflow: hidden;
    text-align: right;
    text-overflow: ellipsis;
    white-space: nowrap;
    user-select: text;
  }
  .tune {
    display: grid;
    gap: 10px;
    padding-top: 14px;
    border-top: 1px solid var(--line);
  }
</style>
