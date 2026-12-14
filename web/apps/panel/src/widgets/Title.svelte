<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import { useStore } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ text?: string; align?: 'start' | 'center' }> } = $props();
  const opts = useStore(ctx.options);
</script>

<div class="w-main"><h2 class="title" class:center={opts.value.align === 'center'}>{opts.value.text}</h2></div>

<style>
  .title { margin: 0; font-size: clamp(1.25rem, calc(var(--cell, 64px) * 0.5), 2.2rem); font-weight: 600; line-height: 1.15; overflow-wrap: anywhere; }
  .center { text-align: center; width: 100%; }
</style>