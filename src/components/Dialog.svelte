<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import { pop } from "../lib/motion";
  import Icon from "./Icon.svelte";

  let { title, width = 540, onclose, onsubmit, children, footer }: {
    title: string;
    width?: number;
    onclose: () => void;
    onsubmit?: () => void;
    children: Snippet;
    footer?: Snippet;
  } = $props();

  let el: HTMLDialogElement;
  $effect(() => {
    el.showModal();
    el.querySelector<HTMLElement>("[data-focus]")?.focus();
  });
</script>

<dialog bind:this={el} transition:pop|global style:width="{width}px" aria-label={title} {onclose} oncancel={(e) => (e.preventDefault(), onclose())}>
  <form onsubmit={(e) => (e.preventDefault(), onsubmit?.())}>
    <header>
      <h2>{title}</h2>
      <button type="button" class="icon" title={t("close")} aria-label={t("close")} onclick={onclose}><Icon name="x" /></button>
    </header>
    <div class="content">{@render children()}</div>
    {#if footer}<footer>{@render footer()}</footer>{/if}
  </form>
</dialog>

<style>
  dialog {
    max-width: calc(100vw - 40px);
    max-height: calc(100vh - 60px);
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--panel);
    color: inherit;
    box-shadow: var(--shadow);
    overflow: hidden;
  }
  dialog::backdrop {
    background: oklch(0.13 0.02 222 / 0.5);
    animation: fade 0.25s;
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  form {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 62px);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 14px 8px 20px;
  }
  h2 {
    min-width: 0;
    overflow-wrap: anywhere;
    font-size: 20px;
    font-weight: 640;
    line-height: 1.25;
  }
  .content {
    display: grid;
    grid-auto-rows: max-content;
    gap: 14px;
    padding: 8px 20px 20px;
    overflow-y: auto;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 12px 20px;
    border-top: 1px solid var(--line);
  }
</style>
