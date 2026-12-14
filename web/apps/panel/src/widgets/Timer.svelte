<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { clock, createCountdown, minutesList } from './countdown.svelte';
  import { useStore } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; presets?: string }> } = $props();
  const opts = useStore(ctx.options);
  const presets = $derived(minutesList(opts.value.presets, [1, 5, 10]));
  let picked = $state(0);
  let done = $state(false);
  const cd = createCountdown(() => {
    done = true;
    ctx.attention(true);
    ctx.bridge?.haptic('heavy');
  });
  const total = $derived((presets.includes(picked) ? picked : (presets[0] ?? 1)) * 60_000);
  $effect(() => {
    if (!cd.running && !done) cd.set(total);
  });
  $effect(() => () => {
    cd.destroy();
    ctx.attention(false);
  });
  function choose(m: number): void {
    picked = m;
    done = false;
    ctx.attention(false);
    cd.set(m * 60_000);
  }
  function reset(): void {
    done = false;
    ctx.attention(false);
    cd.set(total);
  }
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.timer.name')}</div>
<div class="w-main"><span class="w-hero num" data-done={done ? 'true' : 'false'} role="timer" aria-live="off">{done ? ctx.t('widget.timer.done') : clock(cd.ms)}</span></div>
<div class="chips">
  {#each presets as m (m)}
    <button class="btn" type="button" aria-pressed={total === m * 60_000 ? 'true' : 'false'} disabled={cd.running} onclick={() => choose(m)}>{ctx.t('widget.timer.minutes', { n: m })}</button>
  {/each}
</div>
<div class="btns">
  {#if cd.running}
    <button class="btn" type="button" onclick={() => cd.pause()}>{ctx.t('widget.timer.pause')}</button>
  {:else if !done}
    <button class="btn primary" type="button" onclick={() => cd.start()}>{ctx.t('widget.timer.start')}</button>
  {/if}
  <button class="btn" type="button" onclick={reset}>{ctx.t('widget.timer.reset')}</button>
</div>
