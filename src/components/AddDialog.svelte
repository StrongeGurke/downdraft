<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "../lib/api";
  import { linkName, size } from "../lib/format";
  import { errorText, t } from "../lib/i18n.svelte";
  import { readSources } from "../lib/sources";
  import { accountName, queueName, store } from "../lib/store.svelte";
  import type { Failure, NewDownload, Probe, Route, SeedRule as SeedRuleType } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import Toggle from "./Toggle.svelte";
  import SeedRule from "./SeedRule.svelte";
  import VideoChoice from "./VideoChoice.svelte";
  import VideoTools from "./VideoTools.svelte";

  let { downloads }: { downloads: NewDownload[] } = $props();
  const given = untrack(() => downloads);

  let text = $state(given.map((d) => d.url).filter(Boolean).join("\n"));
  /** Torrent and NZB files. */
  let sources = $state.raw(given.filter((d) => d.source));
  let urls = $state<string[]>([]);
  let probe = $state<Probe | null>(null);
  let problem = $state<Failure | null>(null);
  let checking = $state(false);
  let busy = $state(false);
  let retry = $state(0);

  let fileName = $state("");
  let dir = $state("");
  let queue = $state("main");
  let referer = $state(given[0]?.referer ?? "");
  let username = $state("");
  let password = $state("");
  let checksum = $state("");
  let limit = $state(0);
  let connections = $state<number | null>(null);
  let route = $state<Route | "">("");
  /** Where it goes: this PC, through an account, or only into the cloud. */
  let picked = $state<"pc" | "via" | "keep" | null>(null);
  let accountId = $state("");
  /** Look for a video on the page instead of loading the page itself. */
  let asVideo = $state(false);
  let video = $state(untrack(() => $state.snapshot(store.settings.video)));
  let seed = $state<SeedRuleType | null>(null);
  let cached = $state(false);
  let airlock = $state(false);
  let upload = $state("");
  let incognito = $state(false);
  let wanted = $state<boolean[]>([]);

  const toolsReady = $derived(["yt-dlp", "ffmpeg"].every((id) => store.components.some((c) => c.id === id && c.installed)));
  const count = $derived(urls.length + sources.length);
  const single = $derived(count === 1);
  const magnets = $derived(urls.some((u) => u.startsWith("magnet:")));
  const kind = $derived(probe?.kind ?? (magnets ? "torrent" : "http"));
  const p2p = $derived(kind === "torrent" || kind === "usenet");
  const list = $derived(probe?.video?.entries ?? []);
  const accounts = $derived(
    store.settings.accounts.filter((a) => {
      const p = store.provider(a);
      return p && (sources.length && !probe ? p.torrents || p.usenet : kind === "torrent" ? p.torrents : kind === "usenet" ? p.usenet : p.links || p.web);
    }),
  );
  const target = $derived.by(() => {
    if (!accounts.length) return "pc";
    if (picked) return picked === "keep" && !canKeep ? "via" : picked;
    return (p2p || sources.length) && accounts.some((a) => a.id === store.settings.cloudFirst) ? (store.settings.cloudKeep ? "keep" : "via") : "pc";
  });
  const partner = $derived(accounts.find((a) => a.id === accountId) ?? accounts.find((a) => a.id === store.settings.cloudFirst) ?? accounts[0]);
  const chosen = $derived(target === "pc" ? undefined : partner);
  const keep = $derived(target === "keep");
  const canKeep = $derived(!!partner && !!store.provider(partner)?.library && (p2p || !!sources.length || !!store.provider(partner)?.web));
  const total = $derived(probe?.files.length ? probe.files.reduce((sum, f, i) => sum + (wanted[i] ? f.size : 0), 0) : (probe?.total ?? null));

  /** Context from the browser belongs to exactly one address. */
  const base = (url: string): NewDownload => {
    const { cookie, userAgent, fileName } = given.find((d) => d.url === url) ?? {};
    return { cookie: cookie ?? "", userAgent, fileName, url, referer: referer || null, username, password, route: route || null, video: asVideo ? $state.snapshot(video) : null };
  };

  // Check the link shortly after typing stops, ignoring outdated answers.
  $effect(() => {
    const [input, files] = [text, sources];
    void [username, password, referer, route, retry, asVideo];
    let current = true;
    const timer = setTimeout(async () => {
      const found = await api.expand(input);
      if (!current) return;
      urls = found;
      probe = null;
      problem = null;
      if (found.length + files.length !== 1) return;
      checking = true;
      try {
        const p = await api.probe(untrack(() => (files[0] ? { ...files[0], route: route || null } : base(found[0]))));
        if (current) {
          probe = p;
          wanted = p.video?.entries.length ? p.video.entries.map(() => true) : p.files.map((f) => f.selected);
        }
      } catch (e) {
        if (current) problem = e as Failure;
      }
      if (current) checking = false;
    }, 300);
    return () => {
      current = false;
      checking = false;
      clearTimeout(timer);
    };
  });

  // TorBox and the like may have a torrent already.
  $effect(() => {
    cached = false;
    if (kind !== "torrent" || !probe || !partner || !store.provider(partner)?.manage) return;
    let current = true;
    api.isCached(partner.id, urls[0] ?? "", probe.source ?? sources[0]?.source ?? null).then((yes) => current && (cached = yes), () => {});
    return () => (current = false);
  });

  async function pick(list: FileList | null | undefined) {
    sources = [...sources, ...(await readSources([...(list ?? [])]))];
  }

  async function agree() {
    if (await store.consent()) retry++;
  }

  async function submit(start: boolean) {
    if (!count || busy) return;
    if ((p2p || sources.length) && !(await store.consent())) return;
    busy = true;
    const some = probe?.files.length && !list.length && wanted.some((w) => !w) ? wanted.flatMap((w, i) => (w ? [i] : [])) : null;
    const common = {
      dir: dir || null, queue, connections, speedLimit: (limit || 0) * 1024, route: route || null, account: chosen?.id ?? null,
      keep: canKeep && keep, airlock: canKeep && keep && airlock, upload: upload || null, incognito, seed: kind === "torrent" && target === "pc" ? $state.snapshot(seed) : null, select: single ? some : null,
    };
    const film = probe?.video ? { video: $state.snapshot(video), kind: undefined } : {};
    const all = list.length ? list.flatMap((e, i): NewDownload[] => (wanted[i] ? [{ url: e.url, ...common, select: null, fileName: e.title, video: $state.snapshot(video) }] : [])) : [
      // The contents of a magnet link are known already, so they are passed on.
      ...urls.map((url): NewDownload => {
        const b = base(url);
        return { ...b, ...common, fileName: single ? fileName || b.fileName : b.fileName, checksum: single ? checksum : null, source: single ? probe?.source : null, ...("video" in film ? { video: film.video, fileName: fileName || probe?.fileName } : {}) };
      }),
      ...sources.map((s): NewDownload => ({ ...s, ...common, fileName: single ? fileName || null : null })),
    ];
    const ids = await store.run(api.add($state.snapshot(all) as NewDownload[], start));
    busy = false;
    if (ids) {
      store.dialog = null;
      store.selection = ids.slice(0, 1);
      if (!start || ids.length > 1) store.toast(t("tAdded", single ? probe?.fileName || linkName(urls[0]) : t("nLinks", ids.length)));
    }
  }

  const browse = async () => (dir = (await api.pickFolder(dir || probe?.dir || store.settings.downloadDir)) ?? dir);
</script>

<Dialog title={t("add")} width={620} onclose={() => (store.dialog = null)} onsubmit={() => submit(true)}>
  <div class="field">
    <span id="adr">{t(count > 1 ? "addresses" : "address")}</span>
    <div class="source">
      <textarea aria-labelledby="adr" data-focus rows={text.includes("\n") ? 5 : 2} spellcheck="false" bind:value={text} onkeydown={(e) => e.key === "Enter" && !e.shiftKey && !text.includes("\n") && count && (e.preventDefault(), submit(true))}></textarea>
      <label class="btn" title={t("chooseFile")}><Icon name="magnet" /><span>{t("chooseFile")}</span><input type="file" accept=".torrent,.nzb" multiple onchange={(e) => pick(e.currentTarget.files)} /></label>
    </div>
  </div>
  {#if sources.length}
    <div class="chips">
      {#each sources as s, i (i)}
        <span class="chip">{s.fileName || t("fileN", i + 1)}<button type="button" aria-label={t("remove")} onclick={() => (sources = sources.filter((x) => x !== s))}><Icon name="x" /></button></span>
      {/each}
    </div>
  {/if}

  <div class="info" aria-live="polite">
    {#if checking}
      <span class="wait"></span><span>{t(magnets ? "checkingMagnet" : "checking")}</span>
    {:else if problem?.code === "consent"}
      <span>{t("consentNeeded")}</span><button type="button" class="link" onclick={agree}>{t("review")}</button>
    {:else if problem}
      <span class="bad">{errorText(problem)}</span>
      
    {:else if count > 1}
      <b>{t("nLinks", count)}</b>
    {:else if probe?.video}
      <b>{list.length ? t("nVideos", list.length) : t("videoFound")}</b>
      {#if probe.total && video.quality === store.settings.video.quality}<span>{t("aboutSize", size(probe.total))}</span>{/if}
      {#if probe.duplicate !== null}<span class="bad">{t("duplicate")}</span>{/if}
    {:else if probe?.page}
      <b>{t("isPage")}</b>
      {#if toolsReady}<button type="button" class="link" onclick={() => (asVideo = true)}>{t("findVideo")}</button>{/if}
    {:else if probe}
      <b>{probe.kind === "hls" ? t("stream") : total === null ? t("unknownSize") : size(total)}</b>
      {#if cached}<span class="good">{t("cachedAt", accountName(partner!))}</span>{/if}
      {#if probe.kind === "torrent" || probe.kind === "usenet"}<span>{t(probe.kind)}</span>{/if}
      {#if !probe.resumable}<span>{t("noResume")}</span>{/if}
      {#if probe.duplicate !== null}<span class="bad">{t("duplicate")}</span>{/if}
    {:else}
      <span>{t("addressHint")}</span>
    {/if}
  </div>

  {#if accounts.length && !probe?.video}
    <div class="field">
      <span id="goal">{t("loadTo")}</span>
      <div class="seg" role="radiogroup" aria-labelledby="goal">
        <button type="button" role="radio" aria-checked={target === "pc"} onclick={() => (picked = "pc")}>{t("thisPc")}</button>
        <button type="button" role="radio" aria-checked={target === "via"} onclick={() => (picked = "via")}>{t("viaCloud", accountName(partner!))}</button>
        {#if canKeep}<button type="button" role="radio" aria-checked={target === "keep"} onclick={() => (picked = "keep")}>{t("onlyCloud", accountName(partner!))}</button>{/if}
      </div>
    </div>
    {#if target !== "pc"}
      <p class="hint">{t(keep ? "keepCloudHint" : "viaCloudHint", accountName(partner!))}</p>
      {#if accounts.length > 1}<label class="field"><span>{t("cloudAccount")}</span><select value={partner!.id} onchange={(e) => (accountId = e.currentTarget.value)}>{#each accounts as a (a.id)}<option value={a.id}>{accountName(a)}</option>{/each}</select></label>{/if}
      {#if keep && store.provider(partner)?.airlock}<Toggle label={t("airlock")} hint={t("airlockHint")} checked={airlock} onchange={(on) => (airlock = on)} />{/if}
    {/if}
  {:else if p2p || sources.length}
    <p class="hint">{t("cloudTip")} <button type="button" class="link" onclick={() => (store.dialog = { kind: "settings", tab: "clouds" })}>{t("addAccount")}</button></p>
  {/if}
  {#if (probe?.page && !probe.video && !toolsReady) || problem?.code === "missing"}
    <div class="card"><p>{t("pageHint")}</p><VideoTools oninstalled={() => ((asVideo = true), retry++)} /></div>
  {/if}
  {#if probe?.video}<VideoChoice value={video} heights={probe.video.heights.length ? probe.video.heights : undefined} onchange={(v) => (video = v)} />{/if}
  {#if list.length}
    <div class="files">
      <label class="file all"><input type="checkbox" checked={wanted.every(Boolean)} onchange={(e) => (wanted = wanted.map(() => e.currentTarget.checked))} /><span>{t("nVideos", list.length)}</span></label>
      {#each list as e, i (i)}<label class="file"><input type="checkbox" bind:checked={wanted[i]} /><span title={e.url}>{e.title}</span></label>{/each}
    </div>
  {/if}
  {#if probe && probe.files.length > 1}
    <div class="files">
      <label class="file all"><input type="checkbox" checked={wanted.every(Boolean)} indeterminate={wanted.some(Boolean) && !wanted.every(Boolean)} onchange={(e) => (wanted = wanted.map(() => e.currentTarget.checked))} /><span>{t("nFiles", probe.files.length)}</span></label>
      {#each probe.files.slice(0, 1000) as f, i (i)}
        <label class="file"><input type="checkbox" bind:checked={wanted[i]} /><span title={f.path}>{f.path}</span><small>{size(f.size)}</small></label>
      {/each}
    </div>
  {/if}

  {#if single && !list.length}
    <label class="field"><span>{t("fileName")}</span><input bind:value={fileName} placeholder={given[0]?.fileName || probe?.fileName} spellcheck="false" /></label>
  {/if}
  <div class="two">
    <div class="field">
      <span id="dir">{t("folder")}</span>
      <div class="pick"><input aria-labelledby="dir" bind:value={dir} placeholder={probe?.dir ?? store.settings.downloadDir} spellcheck="false" /><button type="button" class="btn" onclick={browse}>{t("browse")}</button></div>
    </div>
    <label class="field"><span>{t("queue")}</span>
      <select bind:value={queue}>{#each store.queues as q (q.id)}<option value={q.id}>{queueName(q)}</option>{/each}</select>
    </label>
  </div>

  {#if p2p && (route || store.settings.p2pRoute) === "tor"}<p class="hint">{t("torP2p")}</p>{/if}
  <details>
    <summary>{t("more")}</summary>
    {#if kind === "torrent" && target === "pc"}
      <div class="more"><SeedRule label={t("seedAfter")} rule={seed ?? store.settings.torrent.seed} onchange={(r) => (seed = r)} /></div>
    {/if}
    <div class="grid more">
      <label class="field"><span>{t("route")}</span>
        <select bind:value={route}><option value="">{t("defaultValue")}</option>{#each ["direct", "vpn", "proxy", "tor"] as const as r (r)}<option value={r}>{t(`route_${r}`)}</option>{/each}</select>
      </label>
      <label class="field"><span>{t("copyToLabel")}</span>
        <select bind:value={upload} disabled={!store.settings.destinations.length}><option value="">{t("nowhere")}</option>{#each store.settings.destinations as d (d.id)}<option value={d.id}>{d.name}</option>{/each}</select>
      </label>
      <label class="field"><span>{t("username")}</span><input bind:value={username} autocomplete="off" /></label>
      <label class="field"><span>{t("password")}</span><input type="password" bind:value={password} autocomplete="off" /></label>
      <label class="field"><span>{t("speedLimitItem")}</span><input type="number" min="0" bind:value={limit} /></label>
      <label class="field"><span>{t("connections")}</span><input type="number" min="1" max="32" placeholder={String(store.settings.connections)} bind:value={connections} /></label>
      {#if !p2p}<label class="field wide"><span>{t("referer")}</span><input bind:value={referer} spellcheck="false" /></label>{/if}
      {#if single && !p2p}<label class="field wide"><span>{t("checksum")}</span><input bind:value={checksum} spellcheck="false" /></label>{/if}
      <div class="wide"><Toggle label={t("incognito")} hint={t("incognitoHint")} checked={incognito} onchange={(on) => (incognito = on)} /></div>
    </div>
  </details>

  {#snippet footer()}
    <button type="button" class="btn" disabled={!count || busy} onclick={() => submit(false)}>{t("later")}</button>
    <button class="btn main" disabled={!count || busy}><Icon name={canKeep && keep ? "cloud" : "download"} />{t("start")}</button>
  {/snippet}
</Dialog>

<style>
  .source {
    display: flex;
    gap: 6px;
  }
  .source .btn {
    flex: none;
    flex-direction: column;
    gap: 6px;
    width: 92px;
    font-size: 13px;
  }
  .source input {
    display: none;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: -6px;
  }
  .chip {
    gap: 4px;
    padding-right: 4px;
  }
  .chip button {
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
  }
  .chip :global(svg) {
    width: 13px;
    height: 13px;
  }
  .info {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
    min-height: 21px;
    margin-top: -6px;
    color: var(--dim);
  }
  .info b {
    color: var(--text);
  }
  .files {
    max-height: 190px;
    padding: 4px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    overflow-y: auto;
  }
  .file {
    display: flex;
    align-items: center;
    gap: 9px;
    min-height: 28px;
    padding: 0 8px;
    border-radius: 6px;
  }
  .file:hover {
    background: var(--hover);
  }
  .all {
    font-weight: 600;
  }
  .file input {
    width: 15px;
    height: 15px;
    margin: 0;
    accent-color: var(--a);
  }
  .file span {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .file small {
    color: var(--dim);
    font-size: 13px;
  }
  .two {
    display: grid;
    grid-template-columns: 1fr 170px;
    gap: 12px;
  }
  .more {
    padding-top: 12px;
  }
  summary {
    width: fit-content;
    color: var(--dim);
  }
  summary:hover {
    color: var(--text);
  }
</style>
