<!-- Plays files from the cloud. The page only ever sees an address on this PC. -->
<script lang="ts">
  import type Hls from "hls.js";
  import { api } from "../lib/api";
  import { errorText, t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import type { StreamInfo } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";

  let { account, reference, name }: { account: string; reference: string; name: string } = $props();
  let video = $state<HTMLVideoElement>();
  let info = $state.raw<StreamInfo | null>(null);
  let problem = $state("");
  let audio = $state(0);
  let subtitle = $state(-1);
  let quality = $state(-1);
  let original = $state(false);
  let hls: Hls | null = null;
  const levels = [[7, 2160], [6, 1440], [5, 1080], [4, 720], [3, 480]] as const;
  const manage = $derived(!!store.provider(account)?.manage);

  $effect(() => {
    const wish = { audio, subtitle: subtitle < 0 ? null : subtitle, quality: quality < 0 ? null : quality, original };
    let current = true;
    const at = video?.currentTime ?? 0;
    info = null;
    problem = "";
    api.stream(account, reference, wish).then(
      async (s) => {
        if (!current || !video) return;
        info = s;
        if (s.playlist) {
          const { default: Player } = await import("hls.js");
          if (!current) return;
          hls = new Player({ startPosition: at || -1 });
          hls.on(Player.Events.ERROR, (_, e) => e.fatal && (problem = t("cannotPlay")));
          hls.loadSource(s.url);
          hls.attachMedia(video);
        } else {
          video.src = s.url;
          video.currentTime = at;
        }
        video.play().catch(() => {});
      },
      (e) => current && (problem = errorText(e)),
    );
    return () => {
      current = false;
      hls?.destroy();
      hls = null;
      video?.removeAttribute("src");
      video?.load();
    };
  });
  const external = async () => {
    // Other players know every format, so they get the file as it is.
    const s = info?.original ? info : await store.run(api.stream(account, reference, { original: true }));
    if (s) store.run(api.playExternal(s.url));
    video?.pause();
  };
</script>

<Dialog title={name} width={980} onclose={() => (store.dialog = null)}>
  <div class="screen">
    <!-- svelte-ignore a11y_media_has_caption -->
    <video bind:this={video} controls playsinline onerror={() => info && (problem = t("cannotPlay"))}></video>
    {#if problem}<p class="over bad">{problem}</p>{:else if !info}<p class="over"><span class="wait"></span>{t("loading")}</p>{/if}
  </div>
  <div class="bar">
    {#if manage}
      <label class="field"><span>{t("quality")}</span><select bind:value={quality} disabled={original}><option value={-1}>{t("original")}</option>{#each levels as [id, h] (id)}<option value={id}>{h}p</option>{/each}</select></label>
      {#if (info?.audios.length ?? 0) > 1}<label class="field"><span>{t("audioTrack")}</span><select bind:value={audio}>{#each info!.audios as a, i (i)}<option value={i}>{a}</option>{/each}</select></label>{/if}
      {#if info?.subtitles.length}<label class="field"><span>{t("subtitles")}</span><select bind:value={subtitle}><option value={-1}>{t("no")}</option>{#each info.subtitles as a, i (i)}<option value={i}>{a}</option>{/each}</select></label>{/if}
    {/if}
    <span class="grow"></span>
    <button type="button" class="btn" onclick={external}><Icon name="external-link" />{t("otherPlayer")}</button>
  </div>
</Dialog>

<style>
  .screen {
    position: relative;
    justify-self: center;
    width: min(100%, calc((100vh - 250px) * 16 / 9));
    aspect-ratio: 16 / 9;
    border-radius: var(--radius);
    background: #000;
    overflow: hidden;
  }
  video {
    width: 100%;
    height: 100%;
  }
  .over {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 30px;
    color: #ddd;
    text-align: center;
    pointer-events: none;
  }
  .over.bad {
    color: var(--bad);
  }
  .bar {
    display: flex;
    align-items: flex-end;
    gap: 12px;
  }
  .grow {
    flex: 1;
  }
</style>
