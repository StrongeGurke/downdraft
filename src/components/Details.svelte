<script lang="ts">
  import { api } from "../lib/api";
  import { date, decimal, duration, folder, host, percent, rate, size } from "../lib/format";
  import { errorText, t } from "../lib/i18n.svelte";
  import { accountName, queueName, store } from "../lib/store.svelte";
  import Bar from "./Bar.svelte";
  import Graph from "./Graph.svelte";
  import Icon from "./Icon.svelte";

  const r = $derived(store.selected.at(-1));
  const queue = $derived(store.queues.find((q) => q.id === r?.queue));
  const route = $derived(r?.route ?? (r?.kind === "torrent" || r?.kind === "usenet" ? store.settings.p2pRoute : store.settings.route));
  const cloud = $derived(store.settings.accounts.find((a) => a.id === r?.account));
  const target = $derived(store.settings.destinations.find((d) => d.id === r?.upload));
  const files = $derived(r?.files.filter((f) => f.selected) ?? []);
  const history = $derived((r && store.histories[r.id]) || []);
  const facts = $derived.by(() => {
    if (!r) return [];
    const left = r.total && r.speed ? duration((r.total - r.downloaded) / r.speed) : null;
    return [
      [t("status"), r.status === "active" ? (r.stage === "transfer" ? rate(r.speed) : t(`stage_${r.stage}`)) : t(r.status)],
      [t("progress"), r.total ? `${percent(r.downloaded, r.total)}${left ? `, ${t("left", left)}` : ""}` : size(r.downloaded)],
      [t("size"), r.total ? size(r.total) : t("unknownSize")],
      [t("connections"), r.status === "active" ? String(r.activeConnections) : String(r.connections ?? t("defaultValue"))],
      [t("resumable"), r.resumable === null ? "–" : t(r.resumable ? "yes" : "no")],
      ...(r.uploaded ? [[t("uploaded"), size(r.uploaded)]] : []),
      ...(route !== "direct" ? [[t("route"), t(`route_${route}`)]] : []),
      ...(cloud ? [[t("cloud"), accountName(cloud)]] : []),
      ...(target ? [[t("copyToLabel"), target.name]] : []),
      ...(r.report ? [["VirusTotal", r.report.flagged ? t("vtSome", r.report.flagged, r.report.total) : t("vtClean", r.report.total)]] : []),
      ...(r.kind === "torrent" && r.total && r.uploaded ? [[t("ratioLabel"), decimal(r.uploaded / r.total)]] : []),
      ...(r.scan ? [[t("scan"), t(`scan_${r.scan}`)]] : []),
      [t("queue"), queue ? queueName(queue) : "–"],
      [t("source"), r.url ? host(r.url) || t(r.kind) : t(r.kind)],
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
      {#if r.status === "active"}<div class="graph"><Graph bars={history} theme={store.settings.theme + store.settings.accent} /></div>{/if}
      {#if r.status !== "completed"}<Bar row={r} height={14} />{/if}
      {#if r.error}
        {const fix = $derived(store.remedy(r))}
        <div class="card warn"><p class="bad">{errorText(r.error)}</p>{#if fix}<button class="btn" onclick={fix.run}>{fix.label}</button>{/if}</div>
      {/if}
      <dl>
        {#each facts as [label, value] (label)}<dt>{label}</dt><dd title={value}>{value}</dd>{/each}
      </dl>
      {#if r.report}<button class="link" onclick={() => store.run(api.openUrl(`https://www.virustotal.com/gui/file/${r.report!.hash}`))}>{t("vtOpen")}</button>{/if}
      {#if files.length > 1}
        <details>
          <summary>{t("nFiles", files.length)}</summary>
          <ul>
            {#each files.slice(0, 200) as f (f.path)}
              <li><span title={f.path}>{folder(f.path)}</span><small>{r.status === "completed" ? size(f.size) : percent(f.done, f.size || 1, 0)}</small></li>
            {/each}
          </ul>
        </details>
      {/if}
      {#if r.status !== "completed" && r.kind !== "remote"}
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
    padding-top: 4px;
    font-size: 16.5px;
    line-height: 1.3;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .graph {
    height: 72px;
  }
  ul {
    display: grid;
    gap: 6px;
    margin: 10px 0 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    justify-content: space-between;
    gap: 10px;
  }
  li span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small,
  summary {
    color: var(--dim);
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: baseline;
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
