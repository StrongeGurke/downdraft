<script lang="ts">
  import { untrack, type Component } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import { slideIn } from "../lib/motion";
  import { store } from "../lib/store.svelte";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import About from "./settings/About.svelte";
  import Accounts from "./settings/Accounts.svelte";
  import Browser from "./settings/Browser.svelte";
  import General from "./settings/General.svelte";
  import Look from "./settings/Look.svelte";
  import Network from "./settings/Network.svelte";
  import P2p from "./settings/P2p.svelte";
  import Privacy from "./settings/Privacy.svelte";
  import Storage from "./settings/Storage.svelte";
  import Transfers from "./settings/Transfers.svelte";
  import Types from "./settings/Types.svelte";

  let { initial = "general" }: { initial?: string } = $props();
  const pages = [
    ["general", "gear", General],
    ["look", "palette", Look],
    ["transfers", "gauge", Transfers],
    ["types", "file", Types],
    ["privacy", "shield-check", Privacy],
    ["network", "globe", Network],
    ["p2p", "magnet", P2p],
    ["clouds", "cloud", Accounts],
    ["storage", "hard-drive", Storage],
    ["browser", "puzzle", Browser],
    ["about", "info", About],
  ] as const satisfies readonly (readonly [string, string, Component])[];
  let tab = $state(untrack(() => Math.max(0, pages.findIndex((p) => p[0] === initial))));
  let forward = $state(true);
  const Page = $derived(pages[tab][2]);
  function go(i: number) {
    forward = i > tab;
    tab = i;
  }
  function key(e: KeyboardEvent) {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    go((tab + step + pages.length) % pages.length);
    (e.currentTarget as HTMLElement).querySelectorAll("button")[tab].focus();
  }
</script>

<Dialog title={t("settings")} width={780} onclose={() => (store.dialog = null)}>
  <div class="frame">
    <div class="tabs" role="tablist" aria-orientation="vertical" tabindex="-1" onkeydown={key}>
      <span class="marker" style:transform="translateY({tab * 36}px)"></span>
      {#each pages as [id, icon], i (id)}
        <button type="button" class="entry" role="tab" tabindex={tab === i ? 0 : -1} aria-selected={tab === i} onclick={() => go(i)}><Icon name={icon} /><span>{t(id)}</span></button>
      {/each}
    </div>
    {#key tab}<div class="page" role="tabpanel" aria-label={t(pages[tab][0])} in:slideIn={{ x: forward ? 26 : -26 }}><Page /></div>{/key}
  </div>
</Dialog>

<style>
  .frame {
    display: grid;
    grid-template-columns: 184px 1fr;
    gap: 26px;
    height: min(500px, calc(100vh - 170px));
  }
  .tabs {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-left: -10px;
    overflow-y: auto;
  }
  .marker {
    position: absolute;
    inset: 0 0 auto;
    height: 34px;
    border-radius: 8px;
    background: var(--a-soft);
    transition: transform 0.5s var(--spring);
  }
  .entry {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 34px;
    flex: none;
    padding: 0 10px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--dim);
    line-height: 1;
    text-align: left;
    white-space: nowrap;
    transition: color 0.15s;
  }
  .entry:hover {
    color: var(--text);
  }
  [aria-selected="true"] {
    color: var(--text);
    font-weight: 640;
  }
  [aria-selected="true"] > :global(svg) {
    color: var(--a);
  }
  .page {
    display: grid;
    align-content: start;
    gap: 14px;
    min-width: 0;
    padding: 3px 12px 3px 3px;
    overflow: hidden auto;
  }
  .page :global(h3) {
    margin-top: 6px;
    font-size: 16.5px;
    font-weight: 640;
  }
</style>
