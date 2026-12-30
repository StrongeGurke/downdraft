<!-- Quality and format of videos from web pages. -->
<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import type { VideoOptions } from "../lib/types";
  import Toggle from "./Toggle.svelte";
  let { value, heights = [2160, 1440, 1080, 720, 480], onchange }: { value: VideoOptions; heights?: number[]; onchange: (v: VideoOptions) => void } = $props();
  const set = (patch: Partial<VideoOptions>) => onchange({ ...value, ...patch });
  const list = $derived([...new Set([...heights.filter((h) => h >= 240), ...(+value.quality ? [+value.quality] : [])])].sort((a, b) => b - a));
</script>

<div class="grid">
  <label class="field"><span>{t("quality")}</span>
    <select value={value.quality} onchange={(e) => set({ quality: e.currentTarget.value })}>
      <option value="best">{t("qualityBest")}</option>
      {#each list as h (h)}<option value={String(h)}>{h}p</option>{/each}
      <option value="audio">{t("audioOnly")}</option>
    </select>
  </label>
  {#if value.quality === "audio"}
    <label class="field"><span>{t("format")}</span>
      <select value={value.audio} onchange={(e) => set({ audio: e.currentTarget.value })}>{#each ["best", "mp3", "m4a", "opus", "flac"] as a (a)}<option value={a}>{a === "best" ? t("asIs") : a.toUpperCase()}</option>{/each}</select>
    </label>
  {:else}
    <label class="field"><span>{t("format")}</span>
      <select value={value.container} onchange={(e) => set({ container: e.currentTarget.value as VideoOptions["container"] })}>{#each ["mp4", "mkv", "auto"] as const as c (c)}<option value={c}>{c === "auto" ? t("asIs") : c.toUpperCase()}</option>{/each}</select>
    </label>
  {/if}
</div>
{#if value.quality !== "audio"}
  <Toggle label={t("subtitles")} checked={value.subtitles} onchange={(subtitles) => set({ subtitles })} />
  {#if value.subtitles}<label class="field"><span>{t("languages")}</span><input value={value.languages} spellcheck="false" onchange={(e) => set({ languages: e.currentTarget.value })} /></label>{/if}
{/if}
