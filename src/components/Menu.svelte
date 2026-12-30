<script lang="ts" module>
  const menu = $state({ open: false, x: 0, y: 0 });
  export function openMenu(x: number, y: number) {
    Object.assign(menu, { open: true, x, y });
  }
</script>

<script lang="ts">
  import { api } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { queueName, store } from "../lib/store.svelte";

  let el = $state<HTMLElement>();
  let height = $state(0);
  let width = $state(0);

  interface Entry {
    label: string;
    run: () => unknown;
    danger?: boolean;
  }
  const groups = $derived.by((): Entry[][] => {
    const rows = store.selected;
    const ids = rows.map((r) => r.id);
    const one = rows.length === 1 ? rows[0] : null;
    const running = rows.some((r) => r.status === "active" || r.status === "queued");
    const halted = rows.some((r) => r.status === "paused" || r.status === "failed");
    const open = rows.some((r) => r.status !== "completed");
    const here = one && !one.moved && one.kind !== "remote";
    const finished = rows.length > 0 && rows.every((r) => r.status === "completed" && !r.moved && r.kind !== "remote");
    const entry = (on: unknown, label: string, run: () => unknown, danger = false): Entry[] => (on ? [{ label, run, danger }] : []);
    return [
      [
        ...entry(one?.status === "completed" && here, t("open"), () => store.open(one!.id)),
        ...entry(one && here, t("reveal"), () => api.revealFile(one!.id)),
        ...entry(running, t("pause"), () => api.pause(ids)),
        ...entry(halted, t("resume"), () => api.resume(ids)),
        ...entry(true, t("restart"), () => api.restart(ids)),
        ...entry(rows.some((r) => r.seeding), t("seedStop"), () => api.setSeeding(rows.filter((r) => r.seeding).map((r) => r.id), false)),
        ...entry(finished && rows.every((r) => r.kind === "torrent" && !r.seeding), t("seedStart"), () => api.setSeeding(ids, true)),
      ],
      [
        ...entry(open, t("prioritize"), () => api.prioritize(ids)),
        ...store.queues.filter((q) => open && store.queues.length > 1 && rows.some((r) => r.queue !== q.id)).map((q) => ({ label: t("moveTo", queueName(q)), run: () => api.moveToQueue(ids, q.id) })),
      ],
      finished ? store.settings.destinations.map((d) => ({ label: t("copyTo", d.name), run: () => api.sendTo(ids, d.id) })) : [],
      [
        ...entry(rows.length, t("copyUrl"), () => navigator.clipboard.writeText(rows.map((r) => r.url).join("\n"))),
        ...entry(one && one.status !== "completed" && one.status !== "active" && ["http", "hls"].includes(one.kind), t("changeUrl"), () => (store.dialog = { kind: "url", id: one!.id })),
        ...entry(one, t("details"), () => (store.details = true)),
      ],
      entry(rows.length, t("remove"), () => (store.dialog = { kind: "remove", ids }), true),
    ].filter((g) => g.length);
  });

  const close = () => (menu.open = false);

  $effect(() => {
    if (!menu.open || !el) return;
    const before = document.activeElement as HTMLElement | null;
    el.querySelector<HTMLElement>("button")?.focus({ focusVisible: false } as FocusOptions);
    return () => before?.focus();
  });

  function key(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === "Escape" || e.key === "Tab") close();
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const all = [...el!.querySelectorAll<HTMLElement>("button")];
    all[(all.indexOf(document.activeElement as HTMLElement) + step + all.length) % all.length].focus();
  }
</script>

<svelte:window onblur={close} onresize={close} onpointerdown={(e) => menu.open && !el?.contains(e.target as Node) && close()} />

{#if menu.open && store.selected.length}
  <div
    class="menu"
    bind:this={el}
    bind:offsetHeight={height}
    bind:offsetWidth={width}
    style:left="{Math.max(6, Math.min(menu.x, innerWidth - width - 6))}px"
    style:top="{Math.max(6, Math.min(menu.y, innerHeight - height - 6))}px"
    role="menu"
    tabindex="-1"
    onkeydown={key}
  >
    {#each groups as group, i (i)}
      {#if i}<hr />{/if}
      {#each group as e (e.label)}
        <button role="menuitem" class={{ danger: e.danger }} onclick={() => (close(), store.run(Promise.resolve(e.run())))}>{e.label}</button>
      {/each}
    {/each}
  </div>
{/if}

<style>
  .menu {
    position: fixed;
    z-index: 20;
    min-width: 200px;
    padding: 5px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--raised);
    box-shadow: var(--shadow);
  }
  button {
    display: block;
    width: 100%;
    padding: 7px 10px;
    border: 0;
    border-radius: 6px;
    background: none;
    text-align: left;
  }
  button:hover,
  button:focus {
    background: var(--hover);
    outline: none;
  }
  .danger {
    color: var(--bad);
  }
  hr {
    margin: 5px 8px;
    border: 0;
    border-top: 1px solid var(--line);
  }
</style>
