<!-- Confirmations and one-field dialogs. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { queueName, store, type Dialog as Which } from "../lib/store.svelte";
  import Dialog from "./Dialog.svelte";
  import Toggle from "./Toggle.svelte";

  let { dialog }: { dialog: Extract<Which, { kind: "remove" | "url" | "countdown" }> } = $props();
  const d = untrack(() => dialog);
  const close = () => (store.dialog = null);

  let deleteFiles = $state(false);
  let url = $state(d.kind === "url" ? (store.rows[d.id]?.url ?? "") : "");
  let seconds = $state(30);
  const actions = { none: "actNone", exit: "actExit", sleep: "actSleep", shutdown: "actShutdown" } as const;

  const rows = d.kind === "remove" ? d.ids.map((id) => store.rows[id]).filter(Boolean) : [];
  const queue = d.kind === "countdown" ? store.queues.find((q) => q.id === d.queue) : undefined;

  function act() {
    if (d.kind === "countdown") store.run(api.finishAction(d.action));
    close();
  }
  $effect(() => {
    if (d.kind !== "countdown") return;
    const timer = setInterval(() => --seconds <= 0 && (clearInterval(timer), act()), 1000);
    return () => clearInterval(timer);
  });
</script>

{#if d.kind === "remove"}
  <Dialog title={t("removeTitle", rows.length === 1 ? rows[0].fileName : t("removeMany", rows.length))} width={430} onclose={close} onsubmit={() => (store.run(api.remove(d.ids, deleteFiles)), close())}>
    {#if rows.some((r) => r.status !== "completed")}<p>{t("removeBody")}</p>{/if}
    {#if rows.some((r) => r.status === "completed")}<Toggle label={t("deleteFiles")} checked={deleteFiles} onchange={(on) => (deleteFiles = on)} />{/if}
    {#snippet footer()}
      <button type="button" class="btn" onclick={close}>{t("cancel")}</button>
      <button class="btn main" data-focus>{t("remove")}</button>
    {/snippet}
  </Dialog>
{:else if d.kind === "url"}
  <Dialog title={t("changeUrl")} onclose={close} onsubmit={async () => { await store.run(api.setUrl(d.id, url)); await store.run(api.resume([d.id])); close(); }}>
    <label class="field"><span>{t("address")}</span><textarea data-focus rows="3" spellcheck="false" bind:value={url}></textarea></label>
    {#snippet footer()}<button class="btn main">{t("resume")}</button>{/snippet}
  </Dialog>
{:else}
  <Dialog title={t("countdown", queue ? queueName(queue) : "")} width={430} onclose={close} onsubmit={act}>
    <p>{t("countdownBody", t(actions[d.action]), seconds)}</p>
    {#snippet footer()}
      <button class="btn">{t("now")}</button>
      <button type="button" class="btn main" data-focus onclick={close}>{t("cancel")}</button>
    {/snippet}
  </Dialog>
{/if}
