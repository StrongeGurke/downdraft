<!-- The three programs videos need, installed with one click. -->
<script lang="ts">
  import { api } from "../lib/api";
  import { size } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import ComponentCard from "./ComponentCard.svelte";
  import Icon from "./Icon.svelte";

  let { oninstalled }: { oninstalled?: () => void } = $props();
  const ids = ["yt-dlp", "ffmpeg", "deno"];
  const missing = $derived(store.components.filter((c) => ids.includes(c.id) && !c.installed));
  let busy = $state(false);
  async function all() {
    busy = true;
    for (const c of [...missing]) {
      const list = await store.run(api.installComponent(c.id));
      if (!list) break;
      store.components = list;
    }
    busy = false;
    if (!missing.length) oninstalled?.();
  }
</script>

{#if missing.length}
  <div class="cardhead">
    <b>{t("videoTools")}</b>
    {#if busy}<span class="wait"></span>{:else}<button type="button" class="btn main" onclick={all}><Icon name="download" />{t("installAll", size(missing.reduce((s, c) => s + c.size, 0)))}</button>{/if}
  </div>
{/if}
<ComponentCard id="yt-dlp" why={t("whyYtdlp")} />
<ComponentCard id="ffmpeg" why={t("whyFfmpeg")} />
<ComponentCard id="deno" why={t("whyDeno")} />
