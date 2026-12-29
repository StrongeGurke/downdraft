<script lang="ts" module>
  const paths = {
    plus: "M12 5v14M5 12h14",
    pause: "M9 5v14M15 5v14",
    play: "M8 5l11 7-11 7z",
    folder: "M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
    x: "M6 6l12 12M18 6L6 18",
    gear: "M4 7h9M17 7h3M4 17h3M11 17h9M15 4.5v5M9 14.5v5",
    search: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM16.2 16.2L21 21",
    all: "M4 6h16M4 12h16M4 18h10",
    active: "M12 4v12M7 11.5l5 5 5-5M5 20h14",
    check: "M5 12.5l4.5 4.5L19 7.5",
    alert: "M12 8v5M12 16.5v.01M12 3.5l9 16H3z",
    clock: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7.5V12l3 2",
    video: "M4 6h11v12H4zM15 10.5l5-3v9l-5-3",
    audio: "M9 17.5V6l10-2v11.5M9 17.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0zM19 15.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0z",
    image: "M4 5h16v14H4zM4 16l5-5 4 4 2.5-2.5L20 17M15 9v.01",
    document: "M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6",
    archive: "M4 8h16v12H4zM3 4h18v4H3zM10 12h4",
    program: "M4 5h16v14H4zM4 9h16M7 7v.01M8 13l2 2-2 2M13 17h3",
    other: "M7 3h7l4 4v14H7zM14 3v4h4",
    queue: "M4 6h16M4 11h16M4 16h7M15 14.5l5 3-5 3z",
    gauge: "M4.5 18a9 9 0 1 1 15 0M12 14l4-5",
    edit: "M4 20l1-4L16.5 4.5l3 3L8 19z",
    min: "M6 12h12",
    max: "M7 7h10v10H7z",
  };
  export type IconName = keyof typeof paths;
</script>

<script lang="ts">
  let { name }: { name: IconName | (string & {}) } = $props();
</script>

<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d={paths[name as IconName] ?? paths.other} /></svg>
