<script lang="ts">
  import { onDestroy } from "svelte";
  import { api } from "../../lib/api";
  import { size } from "../../lib/format";
  import { errorText, t } from "../../lib/i18n.svelte";
  import { accountName, store } from "../../lib/store.svelte";
  import type { Account } from "../../lib/types";
  import CloudFirst from "../CloudFirst.svelte";
  import Icon from "../Icon.svelte";
  import Toggle from "../Toggle.svelte";

  const list = $derived(store.settings.accounts);
  const save = (accounts: Account[]) => store.change({ accounts });
  const change = (id: string, patch: Partial<Account>) => save(list.map((a) => (a.id === id ? { ...a, ...patch } : a)));
  const hasKey = (a: Account) => store.secrets.includes(`account:${a.id}`);
  let results = $state<Record<string, { ok: boolean; text: string } | null>>({});
  let code = $state<{ account: string; code: string; url: string } | null>(null);
  let gone = false;
  onDestroy(() => (gone = true));

  async function add(provider: string) {
    if (!provider) return;
    const p = store.providers.find((x) => x.id === provider)!;
    await save([...list, { id: crypto.randomUUID(), provider, name: "", links: p.links }]);
  }
  async function check(a: Account) {
    results[a.id] = null;
    try {
      const i = await api.accountInfo(a.id);
      const until = /^\d+$/.test(i.expires) ? new Date(+i.expires * 1000).toLocaleDateString() : i.expires.slice(0, 10);
      results[a.id] = { ok: true, text: [t("works"), i.plan, i.downloaded && t("loadedThere", size(i.downloaded)), until && t("untilDate", until)].filter(Boolean).join(" · ") };
    } catch (e) {
      results[a.id] = { ok: false, text: errorText(e) };
    }
  }
  async function key(a: Account, e: Event) {
    const el = e.currentTarget as HTMLInputElement;
    const value = el.value.trim();
    el.value = "";
    if (value && (await store.setSecret(`account:${a.id}`, value))) check(a);
  }
  /** The user confirms a short code on the provider's page. */
  async function signIn(a: Account) {
    const s = await store.run(api.startSignIn(a.provider));
    if (!s) return;
    code = { account: a.id, code: s.code, url: s.url };
    store.run(api.openUrl(s.url));
    for (let i = 0; i < 120 && code?.code === s.code && !gone; i++) {
      await new Promise((r) => setTimeout(r, Math.max(3, s.interval) * 1000));
      const done = await api.finishSignIn(a.provider, a.id, s.deviceCode).catch(() => false);
      if (!done) continue;
      code = null;
      store.secrets = [...store.secrets, `account:${a.id}`];
      return check(a);
    }
  }
</script>

<p class="hint">{t("cloudsHint")}</p>
{#each list as a (a.id)}
  {const p = $derived(store.provider(a))}
  {#if p}
    <div class="card">
      <div class="cardhead">
        <Icon name="cloud" /><b>{accountName(a)}</b>
        {#if hasKey(a)}<button type="button" class="btn" disabled={results[a.id] === null} onclick={() => check(a)}>{t("check")}</button>{/if}
        <button type="button" class="icon" title={t("remove")} aria-label={t("remove")} onclick={() => save(list.filter((x) => x.id !== a.id))}><Icon name="trash-2" /></button>
      </div>
      {#if results[a.id]}<p class={results[a.id]!.ok ? "good" : "bad"}>{results[a.id]!.text}</p>{/if}
      {#if code?.account === a.id}
        <p>{t("signInCode")} <b class="code">{code.code}</b> <button type="button" class="link" onclick={() => store.run(api.openUrl(code!.url))}>{t("openPage")}</button></p>
      {/if}
      <div class="field">
        <span id="k-{a.id}">{t("apiKey")}</span>
        <div class="pick">
          <input type="password" autocomplete="off" aria-labelledby="k-{a.id}" placeholder={hasKey(a) ? "••••••••••••" : t("pasteKey")} onchange={(e) => key(a, e)} />
          <button type="button" class="btn" onclick={() => store.run(api.openUrl(p.keyUrl))}><Icon name="external-link" />{t("getKey")}</button>
          {#if p.signIn}<button type="button" class="btn" onclick={() => signIn(a)}>{t("signIn")}</button>{/if}
        </div>
      </div>
      {#if p.links}<Toggle label={t("unlockLinks")} hint={t("unlockLinksHint", p.name)} checked={a.links} onchange={(links) => change(a.id, { links })} />{/if}
    </div>
  {/if}
{/each}
<CloudFirst />
<label class="field"><span>{t("addAccount")}</span>
  <select value="" onchange={(e) => (add(e.currentTarget.value), (e.currentTarget.value = ""))}><option value="">{t("choose")}</option>{#each store.providers as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>
</label>

<style>
  .cardhead > :global(svg:first-child) {
    color: var(--a);
  }
  .code {
    font-size: 19px;
    letter-spacing: 0.08em;
    user-select: text;
  }
</style>
