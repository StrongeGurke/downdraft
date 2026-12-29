<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "../lib/api";
  import { size } from "../lib/format";
  import { errorText, t } from "../lib/i18n.svelte";
  import { queueName, store } from "../lib/store.svelte";
  import type { NewDownload, Probe } from "../lib/types";
  import Dialog from "./Dialog.svelte";

  let { downloads }: { downloads: NewDownload[] } = $props();
  const given = untrack(() => downloads);

  let text = $state(given.map((d) => d.url).join("\n"));
  let urls = $state<string[]>([]);
  let probe = $state<Probe | null>(null);
  let problem = $state("");
  let checking = $state(false);
  let busy = $state(false);

  let fileName = $state("");
  let dir = $state("");
  let queue = $state("main");
  let referer = $state(given[0]?.referer ?? "");
  let username = $state("");
  let password = $state("");
  let checksum = $state("");
  let limit = $state(0);
  let connections = $state<number | null>(null);

  /** Context from the browser belongs to exactly one address. */
  const base = (url: string): NewDownload => {
    const { cookie, userAgent, fileName } = given.find((d) => d.url === url) ?? {};
    return { cookie: cookie ?? "", userAgent, fileName, url, referer: referer || null, username, password };
  };

  // Check the link shortly after typing stops, ignoring outdated answers.
  $effect(() => {
    const input = text;
    void [username, password, referer];
    let current = true;
    const timer = setTimeout(async () => {
      const found = await api.expand(input);
      if (!current) return;
      urls = found;
      probe = null;
      problem = "";
      if (found.length !== 1) return;
      checking = true;
      try {
        const p = await api.probe(untrack(() => base(found[0])));
        if (current) probe = p;
      } catch (e) {
        if (current) problem = errorText(e);
      }
      if (current) checking = false;
    }, 300);
    return () => {
      current = false;
      checking = false;
      clearTimeout(timer);
    };
  });

  async function submit(start: boolean) {
    if (!urls.length || busy) return;
    busy = true;
    const one = urls.length === 1;
    const list = urls.map((url): NewDownload => {
      const b = base(url);
      return { ...b, fileName: one ? fileName || b.fileName : b.fileName, dir: dir || null, queue, connections, speedLimit: (limit || 0) * 1024, checksum: one ? checksum : null };
    });
    const ids = await store.run(api.add($state.snapshot(list) as NewDownload[], start));
    busy = false;
    if (ids) {
      store.dialog = null;
      store.selection = ids.slice(0, 1);
      if (!start || ids.length > 1) store.toast(t("tAdded", one ? probe?.fileName || urls[0] : t("nLinks", ids.length)));
    }
  }

  const browse = async () => (dir = (await api.pickFolder(dir || probe?.dir || store.settings.downloadDir)) ?? dir);
</script>

<Dialog title={t("add")} width={580} onclose={() => (store.dialog = null)} onsubmit={() => submit(true)}>
  <label class="field">
    <span>{t(urls.length > 1 ? "addresses" : "address")}</span>
    <textarea data-focus rows={text.includes("\n") ? 5 : 2} spellcheck="false" bind:value={text} onkeydown={(e) => e.key === "Enter" && !e.shiftKey && !text.includes("\n") && urls.length && (e.preventDefault(), submit(true))}></textarea>
  </label>

  <div class="info" aria-live="polite">
    {#if checking}
      <span class="wait"></span>{t("checking")}
    {:else if problem}
      <span class="bad">{problem}</span>
    {:else if urls.length > 1}
      <b>{t("nLinks", urls.length)}</b>
    {:else if probe}
      <b>{probe.kind === "hls" ? t("stream") : probe.total === null ? t("unknownSize") : size(probe.total)}</b>
      {#if !probe.resumable}<span>{t("noResume")}</span>{/if}
      {#if probe.duplicate !== null}<span class="bad">{t("duplicate")}</span>{/if}
    {:else}
      {t("addressHint")}
    {/if}
  </div>

  {#if urls.length === 1}
    <label class="field"><span>{t("fileName")}</span><input bind:value={fileName} placeholder={given[0]?.fileName || probe?.fileName} spellcheck="false" /></label>
  {/if}
  <div class="two">
    <div class="field">
      <span id="dir">{t("folder")}</span>
      <div class="pick"><input aria-labelledby="dir" bind:value={dir} placeholder={probe?.dir ?? t("folderAuto")} spellcheck="false" /><button type="button" class="btn" onclick={browse}>{t("browse")}</button></div>
    </div>
    <label class="field"><span>{t("queue")}</span>
      <select bind:value={queue}>{#each store.queues as q (q.id)}<option value={q.id}>{queueName(q)}</option>{/each}</select>
    </label>
  </div>

  <details>
    <summary>{t("more")}</summary>
    <div class="grid">
      <label class="field"><span>{t("username")}</span><input bind:value={username} autocomplete="off" /></label>
      <label class="field"><span>{t("password")}</span><input type="password" bind:value={password} autocomplete="off" /></label>
      <label class="field"><span>{t("speedLimitItem")}</span><input type="number" min="0" bind:value={limit} /></label>
      <label class="field"><span>{t("connections")}</span><input type="number" min="1" max="32" placeholder={String(store.settings.connections)} bind:value={connections} /></label>
      <label class="field wide"><span>{t("referer")}</span><input bind:value={referer} spellcheck="false" /></label>
      {#if urls.length === 1}<label class="field wide"><span>{t("checksum")}</span><input bind:value={checksum} spellcheck="false" /></label>{/if}
    </div>
  </details>

  {#snippet footer()}
    <button type="button" class="btn" disabled={!urls.length || busy} onclick={() => submit(false)}>{t("later")}</button>
    <button class="btn main" disabled={!urls.length || busy}>{t("start")}</button>
  {/snippet}
</Dialog>

<style>
  .info {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
    min-height: 20px;
    margin-top: -6px;
    color: var(--dim);
  }
  .info b {
    color: var(--text);
  }
  .bad {
    color: var(--bad);
  }
  .wait {
    width: 14px;
    height: 14px;
    border: 2px solid var(--track);
    border-top-color: var(--a);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(1turn);
    }
  }
  .two {
    display: grid;
    grid-template-columns: 1fr 170px;
    gap: 12px;
  }
  .pick {
    display: flex;
    gap: 6px;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
    padding-top: 12px;
  }
  .wide {
    grid-column: 1 / -1;
  }
  summary {
    width: fit-content;
    color: var(--dim);
  }
  summary:hover {
    color: var(--text);
  }
</style>
