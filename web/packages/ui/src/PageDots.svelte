<script lang="ts">
  /** Page indicator. One button for the whole strip: a tap opens the overview (BLUEPRINT.md section 12.4). */
  let { count, current, attention = {}, label, onopen }: {
    count: number;
    current: number;
    /** Page index to a number of items that need the user. Shown as a count, never as a pulse. */
    attention?: Record<number, number>;
    label: string;
    onopen: () => void;
  } = $props();
</script>

{#if count > 1}
  <button class="dots" type="button" aria-label={label} onclick={onopen}>
    {#each Array.from({ length: count }, (_, i) => i) as i (i)}
      <span class="dot" class:current={i === current} aria-hidden="true"></span>
      {#if attention[i]}<span class="count" aria-hidden="true">{attention[i]}</span>{/if}
    {/each}
  </button>
{/if}

<style>
  .dots { position: relative; display: flex; align-items: center; justify-content: center; gap: var(--space-3); min-height: 28px; min-width: 44px;
    margin: 0 auto; padding: 0 var(--space-5); background: transparent; border: 0; border-radius: var(--radius-control); }
  /* The strip is slim, the touch target is not: 44 px tall (DESIGN.md section 14). */
  .dots::after { content: ''; position: absolute; inset: -8px 0; }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--text-muted); }
  .dot.current { width: 8px; height: 8px; background: var(--accent); }
  .count { font-size: var(--fs-micro); font-weight: 500; color: var(--text); margin-inline-start: calc(var(--space-2) * -1); }
</style>
