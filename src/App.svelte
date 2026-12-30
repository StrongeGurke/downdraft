<script lang="ts">
  import { onMount } from "svelte";
  import AddDialog from "./components/AddDialog.svelte";
  import Cloud from "./components/Cloud.svelte";
  import Consent from "./components/Consent.svelte";
  import Details from "./components/Details.svelte";
  import Header from "./components/Header.svelte";
  import Icon from "./components/Icon.svelte";
  import Island from "./components/Island.svelte";
  import List from "./components/List.svelte";
  import Menu from "./components/Menu.svelte";
  import QueueDialog from "./components/QueueDialog.svelte";
  import SettingsDialog from "./components/SettingsDialog.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import SmallDialogs from "./components/SmallDialogs.svelte";
  import Player from "./components/Player.svelte";
  import Welcome from "./components/Welcome.svelte";
  import { api } from "./lib/api";
  import { t } from "./lib/i18n.svelte";
  import { readSources } from "./lib/sources";
  import { store } from "./lib/store.svelte";
  import { applyTheme, hueFor, onSystemTheme } from "./lib/theme";

  let search: HTMLInputElement | undefined = $state();

  onMount(() => {
    onSystemTheme(() => applyTheme(store.settings.theme));
    store.start().then(() => api.ready());
  });
  $effect(() => {
    if (store.ready) applyTheme(store.settings.theme);
  });
  $effect(() => {
    if (store.ready) document.documentElement.style.setProperty("--hue", String(hueFor(store.settings.accent)));
  });

  const typing = (e: Event) => (e.target as HTMLElement).matches?.("input, textarea, select");

  function key(e: KeyboardEvent) {
    if (store.dialog) return;
    if (e.ctrlKey && e.key === "f") {
      e.preventDefault();
      search?.focus();
    } else if (e.ctrlKey && e.key === "n") {
      e.preventDefault();
      store.openAdd();
    } else if (typing(e)) {
      if (e.key === "Escape") (e.target as HTMLElement).blur();
    } else if (e.ctrlKey && e.key === "a") {
      e.preventDefault();
      store.selection = store.visible.map((r) => r.id);
    } else if (e.key === "Delete" && store.selection.length) {
      store.dialog = { kind: "remove", ids: [...store.selection] };
    } else if (e.key === "Escape") {
      if (store.details) store.details = false;
      else store.selection = [];
    } else if ((e.target as HTMLElement).closest("button")) {
      return;
    } else if (e.key === " " && store.selected.length) {
      e.preventDefault();
      store.toggle(store.selected);
    } else if (e.key === "Enter" && store.selected.length === 1) {
      const r = store.selected[0];
      if (r.status === "completed" && !r.moved && r.kind !== "remote") store.open(r.id);
      else store.details = !store.details;
    }
  }

  async function take(text: string) {
    const urls = await api.expand(text);
    if (urls.length) store.openAdd(urls);
  }
  function paste(e: ClipboardEvent) {
    if (store.dialog || typing(e)) return;
    take(e.clipboardData?.getData("text") ?? "");
  }
  function drop(e: DragEvent) {
    e.preventDefault();
    store.dropping = false;
    if (store.dialog) return;
    const files = [...(e.dataTransfer?.files ?? [])];
    if (files.length) return void readSources(files).then((downloads) => downloads.length && (store.dialog = { kind: "add", downloads }));
    take(e.dataTransfer?.getData("text/uri-list") || e.dataTransfer?.getData("text") || "");
  }

</script>

<svelte:window
  onkeydown={key}
  onpaste={paste}
  ondrop={drop}
  ondragover={(e) => (e.preventDefault(), (store.dropping = true))}
  ondragleave={(e) => !e.relatedTarget && (store.dropping = false)}
  oncontextmenu={(e) => !typing(e) && e.preventDefault()}
/>

{#if store.ready}
  <div class="app">
    <div class="title" data-tauri-drag-region>
      <span class="brand" data-tauri-drag-region>Downdraft</span>
      <div class="window">
        <button tabindex="-1" aria-label={t("minimize")} onclick={() => api.window("minimize")}><Icon name="min" /></button>
        <button tabindex="-1" aria-label={t("maximize")} onclick={() => api.window("toggleMaximize")}><Icon name="max" /></button>
        <button tabindex="-1" class="close" aria-label={t("close")} onclick={() => api.window("close")}><Icon name="x" /></button>
      </div>
    </div>
    <div class="main">
      <Sidebar />
      <main>
        <Header bind:search />
        {#if store.view.kind === "cloud"}{#key store.view.id}<Cloud account={store.view.id} />{/key}{:else}<List />{/if}
      </main>
      <Details />
    </div>
  </div>

  {#if store.dialog?.kind === "add"}
    {#key store.dialog}<AddDialog downloads={store.dialog.downloads} />{/key}
  {:else if store.dialog?.kind === "settings"}
    <SettingsDialog initial={store.dialog.tab} />
  {:else if store.dialog?.kind === "welcome"}
    <Welcome />
  {:else if store.dialog?.kind === "queue"}
    <QueueDialog queue={store.dialog.queue} />
  {:else if store.dialog?.kind === "player"}
    <Player {...store.dialog} />
  {:else if store.dialog}
    {#key store.dialog}<SmallDialogs dialog={store.dialog} />{/key}
  {/if}
  {#if store.asking}<Consent />{/if}
  <Island />
  <Menu />
{/if}

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .title {
    display: flex;
    align-items: center;
    height: 52px;
    flex: none;
    padding-left: 20px;
  }
  .brand {
    width: 214px;
    font-size: 18px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }
  .window {
    display: flex;
    align-self: stretch;
    margin-left: auto;
  }
  .window button {
    display: grid;
    place-items: center;
    width: 46px;
    border: 0;
    background: none;
    color: var(--dim);
  }
  .window button :global(svg) {
    width: 16px;
    height: 16px;
    stroke-width: 1.4;
  }
  .window button:hover {
    background: var(--hover);
    color: var(--text);
  }
  .window .close:hover {
    background: #c42b1c;
    color: #fff;
  }
  .main {
    position: relative;
    display: flex;
    flex: 1;
    min-height: 0;
  }
  main {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    container-type: inline-size;
    border-left: 1px solid var(--line);
    border-top: 1px solid var(--line);
    border-top-left-radius: 14px;
    background: var(--panel);
    overflow: hidden;
  }
</style>
