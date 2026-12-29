<script lang="ts">
  import { api } from "../lib/api";
  import { rate } from "../lib/format";
  import { t, type Key } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import { ACCENTS } from "../lib/theme";
  import type { Settings } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import Toggle from "./Toggle.svelte";

  const tabs = ["general", "transfers", "network", "browser", "look"] as const;
  let tab = $state<(typeof tabs)[number]>("general");
  const s = $derived(store.settings);
  const set = (patch: Partial<Settings>) => store.change(patch);
  const int = (e: Event, min: number, max: number) => {
    const el = e.currentTarget as HTMLInputElement;
    const value = Math.min(max, Math.max(min, Math.round(el.valueAsNumber || min)));
    el.value = String(value);
    return value;
  };
  async function copy() {
    await navigator.clipboard.writeText(s.browserToken);
    store.toast(t("copied"), "good");
  }
  async function browse() {
    const downloadDir = await api.pickFolder(s.downloadDir);
    if (downloadDir) set({ downloadDir });
  }
</script>

<Dialog title={t("settings")} width={640} onclose={() => (store.dialog = null)}>
  <div class="frame">
    <div class="tabs" role="tablist" aria-orientation="vertical">
      {#each tabs as id (id)}<button type="button" role="tab" aria-selected={tab === id} onclick={() => (tab = id)}>{t(id)}</button>{/each}
      <span>Downdraft {store.version}</span>
    </div>
    <div class="page" role="tabpanel">
      {#if tab === "general"}
        <div class="field">
          <span id="dl">{t("downloadDir")}</span>
          <div class="pick"><input aria-labelledby="dl" value={s.downloadDir} onchange={(e) => set({ downloadDir: e.currentTarget.value })} spellcheck="false" /><button type="button" class="btn" onclick={browse}>{t("browse")}</button></div>
        </div>
        <Toggle label={t("categoryDirs")} checked={s.useCategoryDirs} onchange={(useCategoryDirs) => set({ useCategoryDirs })} />
        <Toggle label={t("clipboard")} checked={s.watchClipboard} onchange={(watchClipboard) => set({ watchClipboard })} />
        <Toggle label={t("notifications")} checked={s.notifications} onchange={(notifications) => set({ notifications })} />
        <Toggle label={t("tray")} checked={s.closeToTray} onchange={(closeToTray) => set({ closeToTray })} />
        <Toggle label={t("autostart")} checked={s.autostart} onchange={(autostart) => set({ autostart })} />
      {:else if tab === "transfers"}
        <label class="field"><span>{t("maxActive")}</span><input type="number" min="1" max="32" value={s.maxActive} onchange={(e) => set({ maxActive: int(e, 1, 32) })} /></label>
        <label class="field"><span>{t("connectionsPer")}: {s.connections}</span><input type="range" min="1" max="32" value={s.connections} onchange={(e) => set({ connections: int(e, 1, 32) })} /></label>
        <label class="field"><span>{t("retries")}</span><input type="number" min="0" max="100" value={s.retries} onchange={(e) => set({ retries: int(e, 0, 100) })} /></label>
        <Toggle label={s.limitEnabled ? t("limitOn", rate(s.speedLimit)) : t("limit")} checked={s.limitEnabled} onchange={(limitEnabled) => set({ limitEnabled })} />
        <label class="field"><span>{t("limitValue")}</span>
          <input type="number" min="0.1" step="0.1" value={+(s.speedLimit / 1048576).toFixed(2)} onchange={(e) => set({ speedLimit: Math.round(Math.max(0.01, e.currentTarget.valueAsNumber || 1) * 1048576) })} />
        </label>
      {:else if tab === "network"}
        <label class="field"><span>{t("proxy")}</span>
          <select value={s.proxyMode} onchange={(e) => set({ proxyMode: e.currentTarget.value as Settings["proxyMode"] })}>
            <option value="system">{t("proxySystem")}</option><option value="none">{t("proxyNone")}</option><option value="manual" disabled={!s.proxyUrl}>{t("proxyManual")}</option>
          </select>
        </label>
        <label class="field"><span>{t("proxyUrl")}</span><input value={s.proxyUrl} placeholder="http://127.0.0.1:8080, socks5://…" onchange={(e) => set({ proxyUrl: e.currentTarget.value.trim(), ...(e.currentTarget.value.trim() ? {} : { proxyMode: "system" }) })} spellcheck="false" /></label>
        <label class="field"><span>{t("userAgent")}</span><input value={s.userAgent} onchange={(e) => e.currentTarget.value.trim() && set({ userAgent: e.currentTarget.value.trim() })} spellcheck="false" /></label>
      {:else if tab === "browser"}
        <Toggle label={t("integration")} checked={s.browserIntegration} onchange={(browserIntegration) => set({ browserIntegration })} />
        <Toggle label={t("confirmBrowser")} checked={s.confirmBrowser} onchange={(confirmBrowser) => set({ confirmBrowser })} />
        <label class="field"><span>{t("port")}</span><input type="number" min="1024" max="65535" value={s.browserPort} onchange={(e) => set({ browserPort: int(e, 1024, 65535) })} /></label>
        <div class="field">
          <span id="tok">{t("token")}</span>
          <div class="pick"><input aria-labelledby="tok" readonly type="password" value={s.browserToken} /><button type="button" class="btn" onclick={copy}>{t("copy")}</button><button type="button" class="btn" onclick={async () => set({ browserToken: await api.newToken() })}>{t("renew")}</button></div>
        </div>
        <p class="hint">{t("tokenHint")}</p>
      {:else}
        <label class="field"><span>{t("theme")}</span>
          <select value={s.theme} onchange={(e) => set({ theme: e.currentTarget.value as Settings["theme"] })}>
            {#each ["system", "dark", "light"] as v (v)}<option value={v}>{t(v as Key)}</option>{/each}
          </select>
        </label>
        <div class="field">
          <span>{t("accent")}</span>
          <div class="accents" role="radiogroup" aria-label={t("accent")}>
            <button type="button" class="follow" role="radio" aria-checked={!(s.accent in ACCENTS)} onclick={() => set({ accent: "current" })}>{t("accentCurrent")}</button>
            {#each Object.entries(ACCENTS) as [id, hue] (id)}<button type="button" class="dot" role="radio" aria-label={id} aria-checked={s.accent === id} style:--hue={hue} onclick={() => set({ accent: id })}></button>{/each}
          </div>
        </div>
        <label class="field"><span>{t("language")}</span>
          <select value={s.language} onchange={(e) => set({ language: e.currentTarget.value as Settings["language"] })}>
            <option value="system">{t("system")}</option><option value="de">Deutsch</option><option value="en">English</option>
          </select>
        </label>
      {/if}
    </div>
  </div>
</Dialog>

<style>
  .frame {
    display: grid;
    grid-template-columns: 140px 1fr;
    gap: 24px;
    min-height: 330px;
  }
  .tabs {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-left: -10px;
  }
  .tabs button {
    height: 34px;
    padding: 0 10px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--dim);
    text-align: left;
    transition: background 0.15s, color 0.15s;
  }
  .tabs button:hover {
    background: var(--hover);
  }
  .tabs [aria-selected="true"] {
    background: var(--a-soft);
    color: var(--text);
    font-weight: 600;
  }
  .tabs span {
    margin-top: auto;
    padding: 0 10px;
    font-size: 12px;
    color: var(--dim);
  }
  .page {
    display: grid;
    align-content: start;
    gap: 13px;
    min-width: 0;
  }
  .pick {
    display: flex;
    gap: 6px;
  }
  .hint {
    color: var(--dim);
  }
  .accents {
    display: flex;
    align-items: center;
    gap: 9px;
  }
  .accents button {
    height: 30px;
    border: 0;
    border-radius: 99px;
    transition: box-shadow 0.2s;
  }
  .dot {
    width: 30px;
    background: oklch(var(--al) var(--ac) var(--hue));
  }
  .follow {
    padding: 0 14px;
    background: linear-gradient(90deg in oklch, oklch(var(--al) var(--ac) 235), oklch(var(--al) var(--ac) 40));
    color: var(--on-a);
    font-weight: 600;
  }
  .accents [aria-checked="true"] {
    box-shadow: 0 0 0 2px var(--panel), 0 0 0 4px var(--text);
  }
</style>
