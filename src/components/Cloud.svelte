<!-- Everything an account has stored: play it, load it, keep it, tidy it up. -->
<script lang="ts">
  import { api } from "../lib/api";
  import { folder, percent, rate, size } from "../lib/format";
  import { errorText, t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import type { Remote } from "../lib/types";
  import Icon from "./Icon.svelte";

  let { account }: { account: string } = $props();
  let list = $state.raw<Remote[] | null>(null);
  let problem = $state("");
  let open = $state("");
  let files = $state.raw<Remote["files"]>([]);
  let filter = $state("all");
  let sort = $state("new");
  const provider = $derived(store.provider(account));
  const words = $derived(store.query.toLowerCase().split(/\s+/).filter(Boolean));
  const filters = $derived([["all", "all"], ["torrents", "torrent"], ["usenet", "usenet"], ["webdl", "http"], ["queued", "queue"]] as const);
  const shown = $derived.by(() => {
    const found = (list ?? []).filter((r) => words.every((w) => `${r.name} ${r.tags.join(" ")}`.toLowerCase().includes(w)) && (filter === "all" || r.id.startsWith(`${filter}/`)));
    if (sort === "name") return found.toSorted((a, b) => a.name.localeCompare(b.name));
    return sort === "size" ? found.toSorted((a, b) => b.size - a.size) : found;
  });
  const MEDIA = /\.(mp4|m4v|mkv|webm|mov|avi|ts|m2ts|wmv|flv|mpg|mpeg|mp3|flac|m4a|ogg|opus|wav)$/i;

  async function load() {
    try {
      list = await api.library(account);
      problem = "";
    } catch (e) {
      problem = errorText(e);
    }
  }
  $effect(() => {
    load();
    const timer = setInterval(() => document.hidden || load(), 20_000);
    return () => clearInterval(timer);
  });
  async function toggle(r: Remote) {
    if (open === r.id) return void (open = "");
    open = r.id;
    // Some services only list the files of a single entry.
    files = r.files.length ? r.files : ((await store.run(api.remoteFiles(account, r.id))) ?? []);
  }
  async function fetchIt(r: Remote, only: number[] | null = null) {
    if (await store.run(api.fetchFromLibrary(account, r.id, only, { url: "" }))) store.toast(t("tAdded", r.name), "good");
  }
  async function act(p: Promise<unknown>) {
    await store.run(p);
    load();
  }
  async function copy(p: Promise<string>) {
    const text = await store.run(p);
    if (text) {
      await navigator.clipboard.writeText(text);
      store.toast(t("copied"), "good");
    }
  }
  const play = (name: string, reference: string) => (store.dialog = { kind: "player", account, name: folder(name), reference });
</script>

<section>
  <div class="head">
    {#if provider?.manage}
      <div class="seg" role="tablist">{#each filters as [id, label] (id)}<button role="tab" aria-selected={filter === id} onclick={() => (filter = id)}>{id === "all" ? t("everything") : t(label)}</button>{/each}</div>
    {/if}
    <span class="grow"></span>
    <select aria-label={t("sort")} bind:value={sort}><option value="new">{t("sortNew")}</option><option value="name">{t("name")}</option><option value="size">{t("size")}</option></select>
    {#if provider?.manage}<button class="btn" onclick={() => (store.dialog = { kind: "feeds", account })}><Icon name="rss" />{t("feeds")}</button>{/if}
    <button class="icon" title={t("refresh")} aria-label={t("refresh")} onclick={load}><Icon name="refresh-cw" /></button>
  </div>
  {#if problem}<p class="note bad">{problem}</p>
  {:else if !list}<p class="note"><span class="wait"></span>{t("loading")}</p>
  {:else if !shown.length}<p class="note">{t("cloudEmpty")}</p>{/if}
  {#each shown as r (r.id)}
    <div class={["entry", open === r.id && "open"]}>
      <button class="main" aria-expanded={open === r.id} disabled={!r.ready} onclick={() => toggle(r)}>
        <span class="tile" style:--c={r.failed ? 20 : r.airlocked ? 85 : r.ready ? 230 : 155}><Icon name={r.failed ? "alert" : r.airlocked ? "lock" : r.ready ? "cloud" : "cloud-download"} /></span>
        <span class="body">
          <span class="name" title={r.name}>{r.name}</span>
          <small>{#if r.size}{size(r.size)}{/if}{#if r.queued}{t("queued")}{:else if r.failed}&ensp;{r.state || t("failed")}{:else if !r.ready}&ensp;{percent(r.progress, 1)}{#if r.speed}&ensp;{rate(r.speed)}{/if}{/if}{#if r.airlocked}&ensp;AirLock{/if}{#each r.tags as tag (tag)}<span class="tag">{tag}</span>{/each}</small>
          {#if !r.ready && !r.failed && !r.queued}<span class="track"><i style:transform="scaleX({r.progress})"></i></span>{/if}
        </span>
      </button>
      {#if r.queued}<button class="btn" onclick={() => act(api.controlLibrary(account, r.id, "start"))}>{t("startNow")}</button>
      {:else if r.ready}
        {const media = $derived(r.files.filter((f) => MEDIA.test(f.path)))}
        {#if media.length === 1}<button class="icon" title={t("play")} aria-label={t("play")} onclick={() => play(media[0].path, media[0].reference)}><Icon name="play" /></button>{/if}
        <button class="icon" title={t("loadHere")} aria-label={t("loadHere")} onclick={() => fetchIt(r)}><Icon name="download" /></button>
      {/if}
      <button class="icon" title={t("cloudDelete")} aria-label={t("cloudDelete")} onclick={() => (store.dialog = { kind: "cloudDelete", account, id: r.id, name: r.name, then: load })}><Icon name="trash-2" /></button>
    </div>
    {#if open === r.id}
      <div class="inside">
        {#if provider?.manage}
          <div class="acts">
            <button class="btn" onclick={() => (store.dialog = { kind: "rename", account, id: r.id, name: r.name, tags: r.tags, then: load })}><Icon name="tag" />{t("rename")}</button>
            <button class="btn" onclick={() => act(api.editLibrary(account, r.id, { airlocked: !r.airlocked }))}><Icon name="lock" />{t(r.airlocked ? "airlockOff" : "airlockOn")}</button>
            <button class="btn" onclick={() => copy(api.remoteLink(account, `${r.id}/zip`))}><Icon name="archive" />{t("zipLink")}</button>
            {#if r.id.startsWith("torrents/")}
              <button class="btn" onclick={() => copy(api.remoteMagnet(account, r.id))}><Icon name="magnet" />{t("copyMagnet")}</button>
              <button class="btn" onclick={() => act(api.controlLibrary(account, r.id, "reannounce"))}><Icon name="refresh-cw" />{t("reannounce")}</button>
            {/if}
          </div>
        {/if}
        {#each files.slice(0, 500) as f, i (i)}
          <div class="file">
            <span class="name" title={f.path}>{f.path || r.name}</span><small>{f.size ? size(f.size) : ""}</small>
            {#if MEDIA.test(f.path)}<button class="icon" title={t("play")} aria-label={t("play")} onclick={() => play(f.path, f.reference)}><Icon name="play" /></button>{/if}
            <button class="icon" title={t("copyLink")} aria-label={t("copyLink")} onclick={() => copy(api.remoteLink(account, f.reference))}><Icon name="copy" /></button>
            <button class="icon" title={t("loadHere")} aria-label={t("loadHere")} onclick={() => fetchIt(r, [i])}><Icon name="download" /></button>
          </div>
        {/each}
      </div>
    {/if}
  {/each}
</section>

<style>
  section {
    flex: 1;
    min-height: 0;
    padding: 12px 10px;
    overflow: hidden auto;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 10px 8px;
  }
  .head select {
    width: 150px;
  }
  .head .seg button {
    white-space: nowrap;
  }
  .grow {
    flex: 1;
  }
  .note {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 14px 10px;
    color: var(--dim);
  }
  .note.bad {
    color: var(--bad);
  }
  .entry {
    display: flex;
    align-items: center;
    gap: 4px;
    padding-right: 8px;
    border-radius: var(--radius);
  }
  .entry:hover,
  .open {
    background: var(--hover);
  }
  .main {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 14px;
    min-width: 0;
    min-height: 60px;
    padding: 8px 10px;
    border: 0;
    background: none;
    text-align: left;
  }
  .tile {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    flex: none;
    border-radius: 9px;
  }
  .body {
    display: grid;
    flex: 1;
    gap: 3px;
    min-width: 0;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .body .name {
    font-weight: 600;
  }
  small {
    color: var(--dim);
    font-size: 13px;
  }
  .tag {
    margin-left: 8px;
    padding: 1px 7px;
    border-radius: 99px;
    background: var(--track);
  }
  .track {
    display: block;
    height: 4px;
    border-radius: 9px;
    background: var(--track);
    overflow: hidden;
  }
  .track i {
    display: block;
    height: 100%;
    background: var(--a);
    transform-origin: left;
  }
  .inside {
    display: grid;
    gap: 2px;
    margin: 4px 0 12px 64px;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding-bottom: 8px;
  }
  .file {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 34px;
    padding-right: 8px;
  }
  .file .name {
    flex: 1;
  }
</style>
