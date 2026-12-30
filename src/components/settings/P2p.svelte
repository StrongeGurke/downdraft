<script lang="ts">
  import { api } from "../../lib/api";
  import { errorText, t } from "../../lib/i18n.svelte";
  import { int, store } from "../../lib/store.svelte";
  import type { NewsServer, Settings } from "../../lib/types";
  import CloudFirst from "../CloudFirst.svelte";
  import ComponentCard from "../ComponentCard.svelte";
  import SeedRule from "../SeedRule.svelte";
  import Icon from "../Icon.svelte";
  import Toggle from "../Toggle.svelte";

  const s = $derived(store.settings);
  const torrent = (patch: Partial<Settings["torrent"]>) => store.change({ torrent: { ...s.torrent, ...patch } });
  const sites = (i: number, site: Settings["torrent"]["seedSites"][number]) => torrent({ seedSites: s.torrent.seedSites.map((x, n) => (n === i ? site : x)) });
  const usenet = (patch: Partial<Settings["usenet"]>) => store.change({ usenet: { ...s.usenet, ...patch } });
  const server = (id: string, patch: Partial<NewsServer>) => usenet({ servers: s.usenet.servers.map((x) => (x.id === id ? { ...x, ...patch } : x)) });
  const addServer = () => usenet({ servers: [...s.usenet.servers, { id: crypto.randomUUID(), host: "", port: 563, tls: true, username: "", connections: 10, backup: false, enabled: true }] });

  let results = $state<Record<string, { ok: boolean; text: string } | null>>({});
  async function check(x: NewsServer) {
    results[x.id] = null;
    try {
      await api.checkNews($state.snapshot(x), null);
      results[x.id] = { ok: true, text: t("works") };
    } catch (e) {
      results[x.id] = { ok: false, text: errorText(e) };
    }
  }
</script>

<div class={["card", !store.consented && "warn"]}>
  <div class="cardhead"><Icon name={store.consented ? "shield-check" : "shield-alert"} /><b>{t(store.consented ? "consentGiven" : "consentMissing")}</b><button type="button" class="btn" onclick={() => (store.consented ? store.run(api.openUrl("https://github.com/StrongeGurke/downdraft/blob/main/DISCLAIMER.md")) : store.consent())}>{t("review")}</button></div>
</div>
<CloudFirst />
<h3>{t("torrent")}</h3>
<Toggle label={t("dht")} hint={t("dhtHint")} checked={s.torrent.dht} onchange={(dht) => torrent({ dht })} />
<Toggle label={t("giveBack")} hint={t("giveBackHint")} checked={s.torrent.upload} onchange={(upload) => torrent({ upload })} />
<div class="grid">
  <label class="field"><span>{t("uploadLimit")}</span><input type="number" min="0" disabled={!s.torrent.upload} value={Math.round(s.torrent.uploadLimit / 1024)} onchange={(e) => torrent({ uploadLimit: int(e, 0, 1e7) * 1024 })} /></label>
  <label class="field"><span>{t("peers")}</span><input type="number" min="5" max="500" value={s.torrent.peers} onchange={(e) => torrent({ peers: int(e, 5, 500) })} /></label>
</div>
<div class="cardhead"><span class="grow hint">{t("defaultAppHint")}</span><button type="button" class="btn" onclick={() => store.run(api.chooseDefaults())}>{t("defaultApp")}</button></div>

<h3>{t("seedTitle")}</h3>
<SeedRule label={t("seedAfter")} rule={s.torrent.seed} onchange={(seed) => torrent({ seed })} />
{#each s.torrent.seedSites as site, i (i)}
  <div class="card">
    <div class="pick">
      <input aria-label={t("seedSite")} value={site.host} placeholder="tracker.example.org" spellcheck="false" onchange={(e) => sites(i, { ...site, host: e.currentTarget.value.trim() })} />
      <button type="button" class="icon" title={t("remove")} aria-label={t("remove")} onclick={() => torrent({ seedSites: s.torrent.seedSites.filter((_, n) => n !== i) })}><Icon name="trash-2" /></button>
    </div>
    <SeedRule label={t("seedAfter")} rule={site.rule} onchange={(rule) => sites(i, { ...site, rule })} />
  </div>
{/each}
<button type="button" class="btn" onclick={() => torrent({ seedSites: [...s.torrent.seedSites, { host: "", rule: { mode: "always", ratio: 1, hours: 24 } }] })}><Icon name="plus" />{t("seedAddSite")}</button>
<label class="field"><span>{t("maxSeeding")}</span><input type="number" min="1" max="50" value={s.torrent.maxSeeding} onchange={(e) => torrent({ maxSeeding: int(e, 1, 50) })} /></label>
<p class="hint">{t("seedHint")}</p>

<h3>{t("usenet")}</h3>
{#each s.usenet.servers as x (x.id)}
  <div class="card">
    <div class="cardhead">
      <Icon name="newspaper" /><b>{x.host || t("newsServer")}</b>
      <button type="button" class="btn" disabled={!x.host || results[x.id] === null} onclick={() => check(x)}>{t("check")}</button>
      <button type="button" class="icon" title={t("remove")} aria-label={t("remove")} onclick={() => usenet({ servers: s.usenet.servers.filter((y) => y.id !== x.id) })}><Icon name="trash-2" /></button>
    </div>
    {#if results[x.id]}<p class={results[x.id]!.ok ? "good" : "bad"}>{results[x.id]!.text}</p>{/if}
    <div class="grid">
      <label class="field"><span>{t("server")}</span><input value={x.host} placeholder="news.example.com" spellcheck="false" onchange={(e) => server(x.id, { host: e.currentTarget.value.trim() })} /></label>
      <label class="field"><span>{t("port")}</span><input type="number" min="1" max="65535" value={x.port} onchange={(e) => server(x.id, { port: int(e, 1, 65535) })} /></label>
      <label class="field"><span>{t("username")}</span><input value={x.username} autocomplete="off" onchange={(e) => server(x.id, { username: e.currentTarget.value.trim() })} /></label>
      <label class="field"><span>{t("password")}</span><input type="password" autocomplete="off" placeholder={store.secrets.includes(`news:${x.id}`) ? "••••••••" : ""} onchange={(e) => (store.setSecret(`news:${x.id}`, e.currentTarget.value), (e.currentTarget.value = ""))} /></label>
      <label class="field"><span>{t("connections")}</span><input type="number" min="1" max="60" value={x.connections} onchange={(e) => server(x.id, { connections: int(e, 1, 60) })} /></label>
    </div>
    <div>
      <Toggle label={t("tls")} checked={x.tls} onchange={(tls) => server(x.id, { tls, port: tls && x.port === 119 ? 563 : !tls && x.port === 563 ? 119 : x.port })} />
      <Toggle label={t("backup")} checked={x.backup} onchange={(backup) => server(x.id, { backup })} />
    </div>
  </div>
{/each}
<button type="button" class="btn" onclick={addServer}><Icon name="plus" />{t("addServer")}</button>
<Toggle label={t("repair")} checked={s.usenet.repair} onchange={(repair) => usenet({ repair })} />
<Toggle label={t("extract")} checked={s.usenet.extract} onchange={(extract) => usenet({ extract })} />
<Toggle label={t("cleanup")} checked={s.usenet.cleanup} onchange={(cleanup) => usenet({ cleanup })} />
<div class="card"><ComponentCard id="7zip" why={t("why7zip")} /></div>

<style>
  .cardhead > :global(svg) {
    color: var(--a);
  }
  .grow {
    flex: 1;
  }
</style>
