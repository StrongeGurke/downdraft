<!-- Finished and running downloads at a cloud provider. -->
<script lang="ts">
  import { api } from "../lib/api";
  import { percent, rate, size } from "../lib/format";
  import { errorText, t } from "../lib/i18n.svelte";
  import { slideIn } from "../lib/motion";
  import { accountName, store } from "../lib/store.svelte";
  import type { Remote } from "../lib/types";
  import Icon from "./Icon.svelte";

  let { account }: { account: string } = $props();
  let list = $state.raw<Remote[] | null>(null);
  let problem = $state("");
  let loading = $state(false);
  const entry = $derived(store.settings.accounts.find((a) => a.id === account));
  const provider = $derived(store.provider(account));
  const words = $derived(store.query.toLowerCase().split(/\s+/).filter(Boolean));
  const shown = $derived((list ?? []).filter((r) => words.every((w) => r.name.toLowerCase().includes(w))));

  async function load() {
    loading = true;
    try {
      list = await api.library(account);
      problem = "";
    } catch (e) {
      problem = errorText(e);
    }
    loading = false;
  }
  $effect(() => {
    load();
    const timer = setInterval(() => document.hidden || load(), 20_000);
    return () => clearInterval(timer);
  });

  async function fetchIt(r: Remote) {
    if (await store.run(api.fetchFromLibrary(account, r.id, null, { url: "" }))) store.toast(t("tAdded", r.name), "good");
  }
  async function act(p: Promise<unknown>) {
    await store.run(p);
    load();
  }
</script>

<section in:slideIn>
  <div class="head">
    <b>{entry ? accountName(entry) : ""}</b>
    <button class="btn" onclick={() => store.openAdd()}><Icon name="cloud-upload" />{t("add")}</button>
    <button class="icon" title={t("refresh")} aria-label={t("refresh")} onclick={load}><Icon name="refresh-cw" /></button>
  </div>
  {#if problem}<p class="note bad">{problem}</p>
  {:else if !list}<p class="note"><span class="wait"></span>{t("loading")}</p>
  {:else if !shown.length}<p class="note">{t("cloudEmpty")}</p>{/if}
  <div class={["entries", loading && "loading"]}>
    {#each shown as r (r.id)}
      <div class="entry">
        <Icon name={r.failed ? "alert" : r.airlocked ? "lock" : r.ready ? "cloud" : "cloud-download"} />
        <div class="body">
          <span class="name" title={r.name}>{r.name}</span>
          <small>{size(r.size)}{#if r.failed}&ensp;{t("failed")}{:else if !r.ready}&ensp;{percent(r.progress, 1)}{#if r.speed}&ensp;{rate(r.speed)}{/if}{/if}{#if r.airlocked}&ensp;AirLock{/if}</small>
          {#if !r.ready && !r.failed}<div class="track"><i style:transform="scaleX({r.progress})"></i></div>{/if}
        </div>
        {#if provider?.airlock && r.ready && !r.airlocked}<button class="icon" title={t("airlockHint")} aria-label="AirLock" onclick={() => act(api.airlock(account, r.id))}><Icon name="lock" /></button>{/if}
        <button class="icon" disabled={!r.ready} title={t("start")} aria-label={t("start")} onclick={() => fetchIt(r)}><Icon name="download" /></button>
        <button class="icon" title={t("cloudDelete")} aria-label={t("cloudDelete")} onclick={() => (store.dialog = { kind: "cloudDelete", account, id: r.id, name: r.name, then: load })}><Icon name="trash-2" /></button>
      </div>
    {/each}
  </div>
</section>

<style>
  section {
    flex: 1;
    min-height: 0;
    padding: 12px 20px;
    overflow-y: auto;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .head b {
    flex: 1;
    font-size: 19px;
    font-weight: 640;
  }
  .note {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 14px 0;
    color: var(--dim);
  }
  .note.bad {
    color: var(--bad);
  }
  .entries {
    margin: 8px -10px;
    transition: opacity 0.3s;
  }
  .loading {
    opacity: 0.7;
  }
  .entry {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 56px;
    padding: 6px 10px;
    border-radius: var(--radius);
    transition: background 0.15s;
  }
  .entry:hover {
    background: var(--hover);
  }
  .entry > :global(svg) {
    color: var(--a);
  }
  .entry .icon:disabled {
    opacity: 0.35;
  }
  .body {
    display: grid;
    flex: 1;
    gap: 3px;
    min-width: 0;
  }
  .name {
    overflow: hidden;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    color: var(--dim);
    font-size: 13px;
  }
  .track {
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
    transition: transform 0.6s var(--ease);
  }
</style>
