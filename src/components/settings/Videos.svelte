<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { store } from "../../lib/store.svelte";
  import Toggle from "../Toggle.svelte";
  import VideoChoice from "../VideoChoice.svelte";
  import VideoTools from "../VideoTools.svelte";
  const v = $derived(store.settings.video);
</script>

<p class="hint">{t("videosHint")}</p>
<div class="card"><VideoTools /></div>
<VideoChoice value={v} onchange={(video) => store.change({ video })} />
<Toggle label={t("metadata")} checked={v.metadata} onchange={(metadata) => store.change({ video: { ...v, metadata } })} />
