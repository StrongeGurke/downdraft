<!-- Confirmations and one-field dialogs. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { queueName, store, type Dialog as Which } from "../lib/store.svelte";
  import ComponentCard from "./ComponentCard.svelte";
  import Feeds from "./Feeds.svelte";
  import Dialog from "./Dialog.svelte";
  import Toggle from "./Toggle.svelte";

  let { dialog }: { dialog: Extract<Which, { kind: "remove" | "url" | "countdown" | "component" | "risk" | "password" | "cloudDelete" | "rename" | "feeds" }> } = $props();
  const d = untrack(() => dialog);
  const close = () => (store.dialog = null);

  let deleteFiles = $state(false);
  let url = $state(d.kind === "url" ? (store.rows[d.id]?.url ?? "") : "");
  let username = $state("");
  let password = $state("");
  let name = $state(d.kind === "rename" ? d.name : "");
  let tags = $state(d.kind === "rename" ? d.tags.join(", ") : "");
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
{:else if d.kind === "component"}
  <Dialog title={t("componentTitle")} width={500} onclose={close}>
    <p>{t("componentBody")}</p>
    <ComponentCard id={d.id} oninstalled={() => (close(), d.then?.())} />
  </Dialog>
{:else if d.kind === "risk"}
  <Dialog title={t(({ disguised: "riskDisguised", flagged: "riskFlagged", program: "riskProgram" } as const)[d.risk])} width={470} onclose={close} onsubmit={() => (store.run(api.openFile(d.id, true)), close())}>
    <p>{t(({ disguised: "riskDisguisedBody", flagged: "riskFlaggedBody", program: "riskProgramBody" } as const)[d.risk], store.rows[d.id]?.fileName ?? "")}</p>
    {#snippet footer()}
      <button class="btn danger">{t("openAnyway")}</button>
      <button type="button" class="btn main" data-focus onclick={close}>{t("cancel")}</button>
    {/snippet}
  </Dialog>
{:else if d.kind === "password"}
  <Dialog title={t("password")} width={430} onclose={close} onsubmit={async () => (await store.run(api.setLogin(d.id, username, password)), store.run(api.resume([d.id])), close())}>
    <p class="hint">{t("passwordBody")}</p>
    {#if store.rows[d.id]?.kind === "http"}<input autocomplete="off" aria-label={t("username")} placeholder={t("username")} bind:value={username} />{/if}
    <input type="password" autocomplete="off" placeholder={t("password")} aria-label={t("password")} data-focus bind:value={password} />
    {#snippet footer()}<button class="btn main">{t("resume")}</button>{/snippet}
  </Dialog>
{:else if d.kind === "cloudDelete"}
  <Dialog title={t("removeTitle", d.name)} width={430} onclose={close} onsubmit={async () => (close(), await store.run(api.deleteFromLibrary(d.account, d.id)), d.then())}>
    <p>{t("cloudDeleteBody")}</p>
    {#snippet footer()}
      <button type="button" class="btn" data-focus onclick={close}>{t("cancel")}</button>
      <button class="btn danger">{t("cloudDelete")}</button>
    {/snippet}
  </Dialog>
{:else if d.kind === "feeds"}
  <Feeds account={d.account} />
{:else if d.kind === "rename"}
  <Dialog title={t("rename")} width={470} onclose={close} onsubmit={async () => (close(), await store.run(api.editLibrary(d.account, d.id, { name: name.trim() || d.name, tags: tags.split(",").map((x) => x.trim()).filter(Boolean) })), d.then())}>
    <label class="field"><span>{t("name")}</span><input data-focus bind:value={name} /></label>
    <label class="field"><span>{t("tags")}</span><input bind:value={tags} placeholder={t("tagsHint")} /></label>
    {#snippet footer()}<button class="btn main">{t("save")}</button>{/snippet}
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
