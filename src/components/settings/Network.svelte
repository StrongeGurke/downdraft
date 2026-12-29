<script lang="ts">
  import { api } from "../../lib/api";
  import { errorText, t } from "../../lib/i18n.svelte";
  import { store } from "../../lib/store.svelte";
  import type { Interface, Route } from "../../lib/types";
  import ComponentCard from "../ComponentCard.svelte";
  import Icon from "../Icon.svelte";
  import Toggle from "../Toggle.svelte";

  const routes = ["direct", "vpn", "proxy", "tor"] as const;
  const s = $derived(store.settings);
  let interfaces = $state.raw<Interface[]>([]);
  $effect(() => void api.interfaces().then((list) => (interfaces = list)));
  const used = $derived(new Set([s.route, s.p2pRoute]));

  let checks = $state<Partial<Record<Route, string>>>({});
  let running = $state<Route | null>(null);
  async function check(route: Route) {
    running = route;
    try {
      const r = await api.checkRoute(route);
      checks[route] = r.ip + (r.tor ? " · Tor" : "");
    } catch (e) {
      checks[route] = errorText(e);
    }
    running = null;
  }
</script>

<div class="grid">
  <label class="field"><span>{t("routeGeneral")}</span>
    <select value={s.route} onchange={(e) => store.change({ route: e.currentTarget.value as Route })}>{#each routes as r (r)}<option value={r}>{t(`route_${r}`)}</option>{/each}</select>
  </label>
  <label class="field"><span>{t("routeP2p")}</span>
    <select value={s.p2pRoute} onchange={(e) => store.change({ p2pRoute: e.currentTarget.value as Route })}>{#each routes as r (r)}<option value={r}>{t(`route_${r}`)}</option>{/each}</select>
  </label>
</div>
<p class="hint">{t("routeHint")}</p>

<div class="card">
  <div class="cardhead"><Icon name="shield-check" /><b>{t("route_vpn")}</b></div>
  <label class="field"><span>{t("vpnAdapter")}</span>
    <select value={s.vpnInterface} onchange={(e) => store.change({ vpnInterface: e.currentTarget.value })}>
      <option value="">{t("vpnAuto")}</option>
      {#each interfaces as i (i.name)}<option value={i.name}>{i.name}{i.tunnel ? " · VPN" : ""}{i.up ? "" : ` (${t("offline")})`}</option>{/each}
      {#if s.vpnInterface && !interfaces.some((i) => i.name === s.vpnInterface)}<option value={s.vpnInterface}>{s.vpnInterface} ({t("offline")})</option>{/if}
    </select>
  </label>
  <p class="hint">{t("vpnHint")}</p>
</div>
<div class="card">
  <div class="cardhead"><Icon name="route" /><b>{t("route_proxy")}</b></div>
  <label class="field"><span>{t("proxyUrl")}</span><input value={s.proxyUrl} placeholder="socks5://127.0.0.1:1080, http://…" onchange={(e) => store.change({ proxyUrl: e.currentTarget.value.trim() })} spellcheck="false" /></label>
</div>
<div class="card">
  <ComponentCard id="tor" />
  <p class="hint">{t("torHint")}</p>
</div>
<div class="card">
  <p class="hint">{t("checkHint")}</p>
  {#each routes as r (r)}
    {#if r === "direct" || used.has(r) || (r === "tor" && store.components.some((c) => c.id === "tor" && c.installed)) || (r === "proxy" && s.proxyUrl) || (r === "vpn" && interfaces.some((i) => i.tunnel && i.up))}
      <div class="cardhead"><span class="name">{t(`route_${r}`)}</span><b class="ip">{checks[r] ?? ""}</b>
        {#if running === r}<span class="wait"></span>{:else}<button type="button" class="btn" disabled={!!running} onclick={() => check(r)}>{t("check")}</button>{/if}
      </div>
    {/if}
  {/each}
</div>
<Toggle label={t("systemProxy")} checked={s.useSystemProxy} onchange={(useSystemProxy) => store.change({ useSystemProxy })} />
<label class="field"><span>{t("userAgent")}</span><input value={s.userAgent} onchange={(e) => e.currentTarget.value.trim() && store.change({ userAgent: e.currentTarget.value.trim() })} spellcheck="false" /></label>

<style>
  .cardhead > :global(svg) {
    color: var(--a);
  }
  .name {
    width: 96px;
  }
  .ip {
    font-weight: 450;
    user-select: text;
  }
</style>
