<!-- Only visible rows exist in the DOM; rows glide to their new place when the
     order changes, which works because they are positioned by transform. -->
<script lang="ts">
  import { api } from "../lib/api";
  import { duration, extension, percent, rate, size } from "../lib/format";
  import { leave } from "../lib/motion";
  import { errorText, t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import type { Row } from "../lib/types";
  import Bar from "./Bar.svelte";
  import Icon from "./Icon.svelte";
  import { openMenu } from "./Menu.svelte";

  const H = 66;
  let scroll = $state(0);
  let height = $state(600);
  let box = $state<HTMLElement>()!;
  let anchor = 0;

  const first = $derived(Math.max(0, Math.floor(scroll / H) - 4));
  const shown = $derived(store.visible.slice(first, first + Math.ceil(height / H) + 8).map((row, i) => ({ row, top: (first + i) * H })));
  // Rows arrive one after another when the list appears, later ones at once.
  let born = $state(false);
  $effect(() => {
    const timer = setTimeout(() => (born = true), 700);
    return () => clearTimeout(timer);
  });
  const chosen = $derived(new Set(store.selection));

  function select(e: MouseEvent | KeyboardEvent, index: number) {
    const id = store.visible[index].id;
    if (e.shiftKey) {
      const [a, b] = [Math.min(anchor, index), Math.max(anchor, index)];
      store.selection = store.visible.slice(a, b + 1).map((r) => r.id);
    } else if (e.ctrlKey && e instanceof MouseEvent) {
      store.selection = chosen.has(id) ? store.selection.filter((x) => x !== id) : [...store.selection, id];
      anchor = index;
    } else {
      store.selection = [id];
      anchor = index;
    }
  }

  function key(e: KeyboardEvent) {
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8, Home: -1e9, End: 1e9 }[e.key];
    if (!step || !store.visible.length) return;
    e.preventDefault();
    const last = store.visible.findIndex((r) => r.id === store.selection.at(-1));
    const next = Math.min(store.visible.length - 1, Math.max(0, last + step));
    const from = anchor;
    select(e, next);
    if (e.shiftKey) {
      anchor = from;
      const id = store.visible[next].id;
      store.selection = [...store.selection.filter((x) => x !== id), id];
    }
    if (next * H < box.scrollTop) box.scrollTop = next * H;
    else if ((next + 1) * H > box.scrollTop + height) box.scrollTop = (next + 1) * H - height;
  }

  function primary(r: Row) {
    if (r.status === "completed") r.kind === "remote" || (r.moved ? store.run(api.revealFile(r.id)) : store.open(r.id));
    else store.details = true;
  }

  const isRunning = (r: Row) => r.status === "active" || r.status === "queued";

  function describe(r: Row): string {
    switch (r.status) {
      case "active": {
        if (r.stage !== "transfer") return t(`stage_${r.stage}`) + (r.percent === null ? "" : ` · ${r.percent} %`);
        if (!r.speed) return t("connecting");
        const left = r.total && r.speed > 1000 ? ` · ${t("left", duration((r.total - r.downloaded) / r.speed))}` : "";
        return rate(r.speed) + left;
      }
      case "failed":
        return r.error ? errorText(r.error) : t("failed");
      case "completed":
        return r.error ? errorText(r.error) : r.scan === "clean" ? t("doneClean") : r.kind === "remote" ? t("doneCloud") : r.moved ? t("doneMoved") : t("done");
      default:
        return t(r.status);
    }
  }
</script>

<div
  class="list"
  bind:this={box}
  bind:clientHeight={height}
  onscroll={() => (scroll = box.scrollTop)}
  onkeydown={key}
  onclick={(e) => e.target === e.currentTarget && (store.selection = [])}
  role="listbox"
  aria-multiselectable="true"
  aria-label={t("all")}
  aria-activedescendant={store.selection.length ? `d${store.selection.at(-1)}` : undefined}
  tabindex="0"
>
  <div class="space" style:height="{store.visible.length * H}px" role="presentation">
    {#each shown as { row: r, top }, i (r.id)}
      <!-- Keyboard input is handled by the listbox. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div
        class={["row", chosen.has(r.id) && "selected", store.fresh[r.id] && "fresh"]}
        style:transform="translateY({top}px)"
        style:animation-delay="{born ? 0 : Math.min(i, 14) * 28}ms"
        out:leave={{ gone: () => !store.rows[r.id] }}
        id="d{r.id}"
        role="option"
        aria-selected={chosen.has(r.id)}
        tabindex="-1"
        onclick={(e) => select(e, first + i)}
        ondblclick={() => primary(r)}
        oncontextmenu={(e) => {
          e.preventDefault();
          if (!chosen.has(r.id)) select(e, first + i);
          openMenu(e.clientX, e.clientY);
        }}
      >
        <span class="ext {r.status}">
          {#if r.kind === "torrent" || r.kind === "usenet" || r.kind === "remote"}<Icon name={r.kind === "remote" ? "cloud" : r.kind === "usenet" ? "newspaper" : "magnet"} />{:else}<span>{extension(r.fileName)}</span>{/if}
        </span>
        <div class="body">
          <div class="line">
            <span class="name" title={r.fileName}>{r.fileName}</span>
            <span class={["state", r.status === "failed" && "bad"]} title={r.status === "failed" ? describe(r) : undefined}>{describe(r)}</span>
          </div>
          {#if r.status !== "completed"}<Bar row={r} />{/if}
          <div class="line meta">
            {#if r.status === "completed"}
              <span>{r.total || r.downloaded ? size(r.total ?? r.downloaded) : "–"}</span>
            {:else}
              <span>{size(r.downloaded)}{#if r.total}&nbsp;/ {size(r.total)}{/if}</span>
              {#if r.total}<span>{percent(r.downloaded, r.total, r.status === "active" ? 1 : 0)}</span>{/if}
            {/if}
          </div>
        </div>
        <div class="tools">
          {#if r.status === "completed"}
            {#if r.kind !== "remote"}<button class="icon" title={t("reveal")} aria-label={t("reveal")} onclick={(e) => (e.stopPropagation(), store.run(api.revealFile(r.id)))}><Icon name="folder" /></button>{/if}
          {:else}
            <button class="icon" title={t(isRunning(r) ? "pause" : "resume")} aria-label={t(isRunning(r) ? "pause" : "resume")} onclick={(e) => (e.stopPropagation(), store.toggle([r]))}>
              <Icon name={isRunning(r) ? "pause" : "play"} />
            </button>
          {/if}
          <button class="icon" title={t("remove")} aria-label={t("remove")} onclick={(e) => (e.stopPropagation(), (store.dialog = { kind: "remove", ids: [r.id] }))}><Icon name="x" /></button>
        </div>
      </div>
    {/each}
  </div>
  {#if !store.visible.length}
    <div class="empty">
      {#if store.all.length}
        <p>{t("emptyFilter")}</p>
      {:else}
        <span class="float"><Icon name="cloud-download" /></span>
        <h3>{t("emptyTitle")}</h3>
        <p>{t("emptyBody")}</p>
        <button class="btn" onclick={() => store.openAdd()}><Icon name="plus" />{t("add")}</button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .list {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    outline: none;
  }
  .space {
    position: relative;
    margin: 0 10px;
    pointer-events: none;
  }
  .row {
    pointer-events: auto;
    position: absolute;
    inset: 0 0 auto;
    display: flex;
    align-items: center;
    gap: 14px;
    height: 66px;
    padding: 0 8px 0 10px;
    border-radius: var(--radius);
    contain: layout style;
    transition: transform 0.45s var(--ease), background 0.15s;
    animation: appear 0.5s var(--ease) backwards;
  }
  @keyframes appear {
    from {
      opacity: 0;
      translate: 0 18px;
    }
  }
  /* A finished download gets a wave of light and its badge jumps. */
  .fresh::before {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: linear-gradient(90deg, var(--a-soft), var(--a-soft) 60%, transparent);
    transform-origin: left;
    animation: wave 1.5s var(--ease) forwards;
    pointer-events: none;
  }
  @keyframes wave {
    from {
      transform: scaleX(0);
    }
    55% {
      opacity: 1;
      transform: scaleX(1);
    }
    to {
      opacity: 0;
    }
  }
  .fresh .ext {
    animation: jump 0.8s var(--spring);
  }
  .fresh .ext::after {
    content: "";
    position: absolute;
    inset: 0;
    border: 2px solid var(--a);
    border-radius: inherit;
    animation: ring 0.9s var(--ease) forwards;
  }
  @keyframes jump {
    from {
      transform: scale(0.6) rotate(-14deg);
    }
  }
  @keyframes ring {
    to {
      opacity: 0;
      transform: scale(1.9);
    }
  }
  .row:hover {
    background: var(--hover);
  }
  .selected,
  .selected:hover {
    background: var(--a-soft);
  }
  .ext {
    position: relative;
    display: grid;
    place-items: center;
    width: 42px;
    height: 42px;
    flex: none;
    border-radius: 9px;
    background: var(--raised);
    color: var(--dim);
    font-size: 12px;
    font-weight: 700;
    line-height: 1;
    transition: background 0.4s, color 0.4s;
  }
  .ext.active {
    background: var(--a);
    color: var(--on-a);
  }
  .ext.failed {
    color: var(--bad);
  }
  .body {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    flex: 1;
    gap: 5px;
    min-width: 0;
  }
  .line {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    white-space: nowrap;
  }
  .name {
    min-width: 90px;
    overflow: hidden;
    text-overflow: ellipsis;
    font-weight: 600;
  }
  .state {
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 55%;
    color: var(--dim);
  }
  .state.bad {
    color: var(--bad);
  }
  .meta {
    font-size: 13px;
    color: var(--dim);
  }
  .tools {
    display: flex;
    flex: none;
  }
  .empty {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 10px;
    padding: 20px;
    text-align: center;
    color: var(--dim);
    pointer-events: none;
  }
  .float :global(svg) {
    width: 54px;
    height: 54px;
    color: var(--a);
    stroke-width: 1.2;
    animation: float 4.5s ease-in-out infinite;
  }
  @keyframes float {
    50% {
      transform: translateY(9px);
    }
  }
  .empty h3 {
    font-size: 24px;
    font-weight: 640;
    color: var(--text);
  }
  .empty .btn {
    margin-top: 8px;
    pointer-events: auto;
  }
</style>
