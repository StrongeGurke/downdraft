<!-- Rests her chin on the edge below; her hair hangs over it. -->
<script lang="ts">
  import nap from "../mascot/nap.webp";
  import rest from "../mascot/rest.webp";
  let { asleep = false, width = 100 }: { asleep?: boolean; width?: number } = $props();
</script>

<img src={asleep ? nap : rest} alt="" draggable="false" style:width="{width}px" style:margin-bottom="{-width * 0.232}px" />

<style>
  img {
    display: block;
    height: auto;
    pointer-events: none;
  }
</style>
