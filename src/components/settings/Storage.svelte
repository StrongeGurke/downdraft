<script lang="ts">
  import { api } from "../../lib/api";
  import { errorText, t } from "../../lib/i18n.svelte";
  import { store } from "../../lib/store.svelte";
  import type { Destination } from "../../lib/types";
  import ComponentCard from "../ComponentCard.svelte";
  import Icon from "../Icon.svelte";
  import Toggle from "../Toggle.svelte";

  const list = $derived(store.settings.destinations);
  const save = (destinations: Destination[]) => store.change({ destinations });
  const change = (id: string, patch: Partial<Destination>) => save(list.map((d) => (d.id === id ? { ...d, ...patch } : d)));
  const service = (d: Destination) => store.services.find((s) => s.id === d.kind);
  const tool = (d: Destination) => (d.kind === "proton" ? "proton" : "rclone");
  const installed = (id: string) => store.components.some((c) => c.id === id && c.installed);
  let results = $state<Record<string, { ok: boolean; text: string } | null>>({});

  async function add(kind: string) {
    const s = store.services.find((x) => x.id === kind);
    if (s) await save([...list, { id: crypto.randomUUID().slice(0, 8), name: s.name, kind, path: "Downdraft", deleteLocal: false }]);
  }
  async function run(d: Destination, what: (id: string) => Promise<unknown>) {
    results[d.id] = null;
    store.signInPage = "";
    try {
      await what(d.id);
      results[d.id] = { ok: true, text: t("works") };
    } catch (e) {
      results[d.id] = { ok: false, text: errorText(e) };
    }
  }
  async function remove(d: Destination) {
    await api.forgetStorage(d.id).catch(() => {});
    save(list.filter((x) => x.id !== d.id));
  }
  const label = (key: string) => t(({ pass: "password", password: "password", user: "username", username: "username", email: "email", host: "server", port: "port", url: "address", region: "region", endpoint: "endpoint", library: "libraryName" } as const)[key] ?? "accessKey");
  const raw = (key: string) => (/key|token|grant|account/.test(key) ? ` (${key})` : "");
</script>

<p class="hint">{t("storageHint")}</p>
{#each list as d (d.id)}
  {const s = $derived(service(d))}
  <div class="card">
    <div class="cardhead">
      <Icon name="hard-drive" /><b>{d.name}</b>
      {#if installed(tool(d))}
        {#if s && !s.fields.length}<button type="button" class="btn" disabled={results[d.id] === null} onclick={() => run(d, api.signInStorage)}>{t("signIn")}</button>{/if}
        <button type="button" class="btn" disabled={results[d.id] === null} onclick={() => run(d, api.checkStorage)}>{t("check")}</button>
      {/if}
      <button type="button" class="icon" title={t("remove")} aria-label={t("remove")} onclick={() => remove(d)}><Icon name="trash-2" /></button>
    </div>
    {#if results[d.id] === null}<p class="busy"><span class="wait"></span>{t(s?.fields.length ? "checkingNow" : "waitBrowser")}{#if store.signInPage && !s?.fields.length}<button type="button" class="link" onclick={() => store.run(api.openUrl(store.signInPage))}>{t("openPage")}</button>{/if}</p>
    {:else if results[d.id]}<p class={results[d.id]!.ok ? "good" : "bad"}>{results[d.id]!.text}</p>{/if}
    {#if !installed(tool(d))}<ComponentCard id={tool(d)} why={t("whyTool", d.name)} />{/if}
    <div class="grid">
      <label class="field"><span>{t("name")}</span><input value={d.name} maxlength="40" onchange={(e) => e.currentTarget.value.trim() && change(d.id, { name: e.currentTarget.value.trim() })} /></label>
      <label class="field"><span>{t("targetFolder")}</span><input value={d.path} spellcheck="false" onchange={(e) => change(d.id, { path: e.currentTarget.value.trim() })} /></label>
      {#each s?.fields ?? [] as f (f.key)}
        {const name = $derived(`storage:${d.id}:${f.key}`)}
        <label class="field"><span>{label(f.key)}{raw(f.key)}{f.optional ? ` – ${t("optional")}` : ""}</span>
          <input type={f.secret ? "password" : "text"} autocomplete="off" spellcheck="false" placeholder={store.secrets.includes(name) ? (f.secret ? "••••••••" : t("stored")) : ""} onchange={(e) => (store.setSecret(name, e.currentTarget.value), (e.currentTarget.value = ""))} />
        </label>
      {/each}
    </div>
    <Toggle label={t("deleteLocal")} hint={t("deleteLocalHint")} checked={d.deleteLocal} onchange={(deleteLocal) => change(d.id, { deleteLocal })} />
  </div>
{/each}
<label class="field"><span>{t("addStorage")}</span>
  <select value="" onchange={(e) => (add(e.currentTarget.value), (e.currentTarget.value = ""))}><option value="">{t("choose")}</option>{#each store.services as s (s.id)}<option value={s.id}>{s.name}</option>{/each}</select>
</label>

<style>
  .cardhead > :global(svg:first-child) {
    color: var(--a);
  }
  .busy {
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--dim);
  }
</style>
