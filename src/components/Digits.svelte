<!-- A number whose digits roll like a mechanical counter. -->
<script lang="ts">
  let { value }: { value: string } = $props();
  // Counted from the right, so a digit keeps its drum when the number grows.
  const chars = $derived([...value].map((c, i, all) => ({ c, key: all.length - i })));
</script>

<span class="digits" aria-hidden="true">
  {#each chars as { c, key } (key)}
    {#if c >= "0" && c <= "9"}
      <span class="drum"><span class="strip" style:transform="translateY(-{+c * 10}%)">{#each { length: 10 }, n}<i>{n}</i>{/each}</span></span>
    {:else}<span>{c}</span>{/if}
  {/each}
</span>
<span class="sr">{value}</span>

<style>
  .digits {
    display: inline-flex;
    line-height: 1;
  }
  .drum {
    height: 1em;
    overflow: hidden;
  }
  .strip {
    display: block;
    transition: transform 0.36s var(--ease);
  }
  i {
    display: block;
    height: 1em;
    font-style: normal;
    line-height: 1;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
</style>
