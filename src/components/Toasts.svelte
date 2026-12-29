<script lang="ts">
  import { flip } from "svelte/animate";
  import { fly } from "svelte/transition";
  import { t } from "../lib/i18n.svelte";
  import { pop } from "../lib/motion";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";
</script>

<div class="toasts" role="status">
  {#each store.toasts as x (x.id)}
    <div class="toast {x.tone}" in:pop={{ y: 30 }} out:fly={{ x: 40, duration: 180 }} animate:flip={{ duration: 220 }}>
      <span>{x.text}</span>
      {#if x.action}<button class="act" onclick={() => (x.action!.run(), store.dismiss(x.id))}>{x.action.label}</button>{/if}
      <i class="life decor" style:animation-duration="{x.life}ms"></i>
      <button class="icon" aria-label={t("close")} onclick={() => store.dismiss(x.id)}><Icon name="x" /></button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 16px;
    bottom: 16px;
    z-index: 30;
    display: grid;
    justify-items: end;
    gap: 8px;
    pointer-events: none;
  }
  .life {
    position: absolute;
    inset: auto 0 0;
    height: 2px;
    background: var(--a);
    transform-origin: left;
    animation: run-out linear forwards;
  }
  @keyframes run-out {
    to {
      transform: scaleX(0);
    }
  }
  .toast {
    position: relative;
    overflow: hidden;
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: 440px;
    min-height: 42px;
    padding: 4px 4px 4px 14px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--raised);
    box-shadow: var(--shadow);
    pointer-events: auto;
  }
  .toast span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bad span {
    color: var(--bad);
  }
  .act {
    padding: 6px 8px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--a);
    font-weight: 640;
    white-space: nowrap;
  }
  .act:hover {
    background: var(--hover);
  }
</style>
