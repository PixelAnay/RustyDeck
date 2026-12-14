<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import { useStore } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ text?: string; label?: string }> } = $props();
  const opts = useStore(ctx.options);
</script>

{#if opts.value.label}<div class="w-label">{opts.value.label}</div>{/if}
<p class="text">{opts.value.text}</p>

<style>
  .text { margin: 0; font-size: var(--fs-body); white-space: pre-wrap; overflow-wrap: anywhere; overflow: hidden; flex: 1; min-height: 0; }
</style>