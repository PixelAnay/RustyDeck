<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import { useStore } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ seconds?: boolean; hour12?: boolean; date?: boolean }> } = $props();
  const opts = useStore(ctx.options);
  let now = $state(Date.now());

  // Wake at the next whole second (or minute when seconds are hidden) instead of polling on a fixed interval.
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
  const time = $derived(ctx.fmt.time(now, { seconds: !!opts.value.seconds, hour12: opts.value.hour12 }));
  const date = $derived(opts.value.date === false ? '' : ctx.fmt.date(now, { long: true }));
</script>

{#if date}<div class="w-label">{date}</div>{/if}
<div class="w-main"><span class="w-hero num clock">{time}</span></div>

<style>
  .clock { white-space: nowrap; }
</style>