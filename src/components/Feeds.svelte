<!-- Feeds the cloud service watches by itself. -->
<script lang="ts">
  import { api } from "../lib/api";
  import { errorText, t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import type { Feed } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";

  let { account }: { account: string } = $props();
  let list = $state.raw<Feed[] | null>(null);
  let problem = $state("");
  let url = $state("");
  let name = $state("");
  let kind = $state("torrent");
  let minutes = $state(60);
  async function load() {
    try {
      list = await api.feeds(account);
    } catch (e) {
      problem = errorText(e);
    }
  }
  load();
  async function act(p: Promise<unknown>) {
    await store.run(p);
    load();
  }
  async function add() {
    if (!url.trim()) return;
    await act(api.addFeed(account, { id: "", url: url.trim(), name: name.trim() || new URL(url.trim()).host, kind, minutes, paused: false }));
    url = name = "";
  }
</script>

<Dialog title={t("feeds")} width={600} onclose={() => (store.dialog = null)} onsubmit={add}>
  <p class="hint">{t("feedsHint")}</p>
  {#if problem}<p class="bad">{problem}</p>{/if}
  {#each list ?? [] as f (f.id)}
    <div class="cardhead">
      <span class="tint" style:--c="45"><Icon name="rss" /></span><b title={f.url}>{f.name}</b><small>{f.paused ? t("paused") : t("everyMinutes", f.minutes)}</small>
      <button type="button" class="icon" title={t("refresh")} aria-label={t("refresh")} onclick={() => act(api.controlFeed(account, f.id, "update"))}><Icon name="refresh-cw" /></button>
      <button type="button" class="icon" title={t(f.paused ? "resume" : "pause")} aria-label={t(f.paused ? "resume" : "pause")} onclick={() => act(api.controlFeed(account, f.id, f.paused ? "resume" : "pause"))}><Icon name={f.paused ? "play" : "pause"} /></button>
      <button type="button" class="icon" title={t("remove")} aria-label={t("remove")} onclick={() => act(api.controlFeed(account, f.id, "delete"))}><Icon name="trash-2" /></button>
    </div>
  {/each}
  <div class="card">
    <label class="field"><span>{t("address")}</span><input bind:value={url} spellcheck="false" placeholder="https://" /></label>
    <div class="grid">
      <label class="field"><span>{t("name")}</span><input bind:value={name} /></label>
      <label class="field"><span>{t("contents")}</span><select bind:value={kind}><option value="torrent">{t("torrent")}</option><option value="usenet">{t("usenet")}</option><option value="webdl">{t("http")}</option></select></label>
    </div>
  </div>
  {#snippet footer()}<button class="btn main" disabled={!url.trim()}><Icon name="plus" />{t("addFeed")}</button>{/snippet}
</Dialog>

<style>
  small {
    color: var(--dim);
  }
</style>
