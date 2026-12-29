<!-- An optional helper program that is fetched from its publisher on demand. -->
<script lang="ts">
  import { api } from "../lib/api";
  import { size } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";

  let { id, why, oninstalled }: { id: string; why?: string; oninstalled?: () => void } = $props();
  const c = $derived(store.components.find((x) => x.id === id));
  const received = $derived(store.installing[id]);
  const busy = $derived(received !== undefined);

  async function install() {
    const list = await store.run(api.installComponent(id));
    if (!list) return;
    store.components = list;
    oninstalled?.();
  }
  async function remove() {
    const list = await store.run(api.removeComponent(id));
    if (list) store.components = list;
  }
</script>

{#if c}
  <div class="component">
    <Icon name={c.installed ? "check" : "puzzle"} />
    <div class="text">
      <b>{c.name} <small>{c.external ? t("found") : c.version}</small></b>
      <small>{why ? `${why} ` : ""}{t("componentBy", c.publisher, c.license, size(c.size))}</small>
      {#if busy}<div class="track"><i style:transform="scaleX({Math.min(1, received / c.size)})"></i></div>{/if}
    </div>
    {#if busy}<span class="wait"></span>
    {:else if !c.installed}<button type="button" class="btn" onclick={install}>{t("install")}</button>
    {:else if !c.external}<button type="button" class="icon" title={t("uninstall")} aria-label={t("uninstall")} onclick={remove}><Icon name="trash-2" /></button>{/if}
  </div>
{/if}

<style>
  .component {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .component > :global(svg) {
    color: var(--a);
  }
  .text {
    display: grid;
    flex: 1;
    gap: 2px;
    min-width: 0;
  }
  small {
    color: var(--dim);
    font-size: 13px;
    font-weight: 400;
    line-height: 1.35;
  }
  .track {
    height: 4px;
    margin-top: 4px;
    border-radius: 9px;
    background: var(--track);
    overflow: hidden;
  }
  .track i {
    display: block;
    height: 100%;
    background: var(--a);
    transform-origin: left;
    transition: transform 0.3s linear;
  }
</style>
