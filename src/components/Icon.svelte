<script lang="ts">
  import { shape } from "../lib/icons";
  let { name }: { name: string } = $props();
</script>

<svg class="i i-{name}" viewBox="0 0 24 24" aria-hidden="true">{@html shape(name)}</svg>
