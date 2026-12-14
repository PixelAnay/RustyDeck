<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import Meter from './Meter.svelte';
  import { useStore } from './use.svelte';

  interface MeterItem { topic: string; field?: string; label?: string; [option: string]: unknown }
  let { ctx }: { ctx: WidgetContext<{ items?: MeterItem[]; label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const items = $derived(
    Array.isArray(opts.value.items) && opts.value.items.length > 0
      ? opts.value.items
      : [{ topic: 'sys.cpu' }, { topic: 'sys.mem' }]
  );
</script>

{#if opts.value.label}<div class="w-label">{opts.value.label}</div>{/if}
<div class="list">
  {#each items as item, i (`${i}:${item.topic}:${item.field ?? ''}`)}<Meter {ctx} {item} />{/each}
</div>

<style>
  .list { flex: 1; min-height: 0; display: flex; flex-direction: column; justify-content: space-around; gap: var(--space-3); overflow: hidden; }
</style>