<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import { useStore } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; seconds?: boolean }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  let now = $state(Date.now());
  $effect(() => {
    const step = opts.value.seconds ? 1000 : 60_000;
    let id: ReturnType<typeof setTimeout>;
    const tick = (): void => {
      now = Date.now();
      id = setTimeout(tick, step - (now % step) + 5);
    };
    tick();
    return () => clearTimeout(id);
  });
  const d = $derived(new Date(now));
  const sec = $derived(d.getSeconds());
  const min = $derived(d.getMinutes() + (opts.value.seconds ? sec / 60 : 0));
  const hour = $derived((d.getHours() % 12) + d.getMinutes() / 60);
  const px = $derived(Math.max(60, Math.min(size.value.w, size.value.h) * size.value.cellPx - 40));
  const ticks = [...Array(12).keys()];
</script>

{#if opts.value.label}<div class="w-label">{opts.value.label}</div>{/if}
<div class="w-main face">
  <svg width={px} height={px} viewBox="-50 -50 100 100" role="img" aria-label={ctx.fmt.time(now, { seconds: !!opts.value.seconds })}>
    <circle r="48" fill="none" stroke="var(--border)" stroke-width="1.5" />
    {#each ticks as i (i)}<line y1="-44" y2="-40" stroke="var(--text-muted)" stroke-width="1.5" transform="rotate({i * 30})" />{/each}
    <line y2="-26" stroke="var(--text)" stroke-width="4" stroke-linecap="round" transform="rotate({hour * 30})" />
    <line y2="-38" stroke="var(--text)" stroke-width="2.5" stroke-linecap="round" transform="rotate({min * 6})" />
    {#if opts.value.seconds}<line y2="-40" stroke="var(--accent)" stroke-width="1.2" stroke-linecap="round" transform="rotate({sec * 6})" />{/if}
  </svg>
</div>

<style>
  .face { align-items: center; justify-content: center; }
</style>
