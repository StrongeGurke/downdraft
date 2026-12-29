<!-- Shown once before the first torrent or Usenet download. -->
<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import Dialog from "./Dialog.svelte";
  let agreed = $state(false);
</script>

<Dialog title={t("consentTitle")} width={560} onclose={() => store.answer(false)} onsubmit={() => agreed && store.answer(true)}>
  <p>{t("consent1")}</p>
  <p><b>{t("consent2")}</b></p>
  <p>{t("consent3")}</p>
  <p>{t("consent4")}</p>
  <label class="agree"><input type="checkbox" bind:checked={agreed} data-focus /><span>{t("consentAgree")}</span></label>
  {#snippet footer()}
    <button type="button" class="btn" onclick={() => store.answer(false)}>{t("cancel")}</button>
    <button class="btn main" disabled={!agreed}>{t("consentAccept")}</button>
  {/snippet}
</Dialog>

<style>
  p {
    line-height: 1.5;
  }
  .agree {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
  .agree input {
    width: 17px;
    height: 17px;
    flex: none;
    margin: 2px 0 0;
    accent-color: var(--a);
  }
</style>
