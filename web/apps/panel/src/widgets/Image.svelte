<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import { useStore } from './use.svelte';
  import { imageSrc } from './image';

  let { ctx }: { ctx: WidgetContext<{ label?: string; src?: string; fit?: string; alt?: string }> } = $props();
  const opts = useStore(ctx.options);
  const src = $derived(imageSrc(opts.value.src));
  let failed = $state(false);
  $effect(() => {
    src;
    failed = false;
  });
</script>

{#if opts.value.label}<div class="w-label">{opts.value.label}</div>{/if}
{#if src && !failed}
  <img {src} alt={opts.value.alt ?? opts.value.label ?? ''} style="object-fit: {opts.value.fit === 'cover' ? 'cover' : 'contain'}" onerror={() => (failed = true)} />
{:else}
  <div class="w-main"><span class="w-nodata">{ctx.t(failed ? 'widget.image.failed' : 'widget.image.setup')}</span></div>
{/if}

<style>
  img { flex: 1; min-height: 0; width: 100%; height: 100%; display: block; border-radius: var(--radius-control); }
</style>
