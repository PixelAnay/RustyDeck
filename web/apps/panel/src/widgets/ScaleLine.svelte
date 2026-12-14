<script lang="ts">
  /** The RustyDeck scale line (DESIGN.md section 6): a hairline with ticks. A marker (accent) shows a position,
   *  a filled segment shows progress. Drawn once, redrawn only when `frac` changes. */
  let { frac, mode = 'marker' }: { frac: number | null; mode?: 'marker' | 'fill' } = $props();
  const ticks = Array.from({ length: 11 }, (_, i) => i * 10);
</script>

<svg class="scale" viewBox="0 0 100 14" preserveAspectRatio="none" aria-hidden="true">
  <line class="base" x1="0" y1="10" x2="100" y2="10" />
  {#each ticks as x (x)}<line class="tick" x1={x} y1="10" x2={x} y2={x % 50 === 0 ? 3 : 6} />{/each}
  {#if frac !== null}
    {#if mode === 'fill'}
      <line class="fill" x1="0" y1="10" x2={frac * 100} y2="10" />
    {:else}
      <line class="marker" x1={frac * 100} y1="1" x2={frac * 100} y2="13" />
    {/if}
  {/if}
</svg>

<style>
  .scale { display: block; width: 100%; height: 14px; flex: none; overflow: visible; }
  line { vector-effect: non-scaling-stroke; fill: none; }
  .base, .tick { stroke: var(--text-muted); stroke-width: 1; }
  .fill { stroke: var(--text); stroke-width: 4; }
  .marker { stroke: var(--accent); stroke-width: 3; }
</style>